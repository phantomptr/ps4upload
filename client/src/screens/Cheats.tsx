import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import { Link, useSearchParams } from "react-router";
import clsx from "clsx";
import { FilePlus, Loader2, RefreshCw, Search, Share2, Sparkles, Trash2 } from "lucide-react";
import {
  addCheatFile,
  EngineError,
  gameIconUrl,
  listCheats,
  listTransfers,
  removeCheats,
  type CheatGame,
} from "../api/engine";
import { BrowseEngine } from "../components/BrowseEngine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { EmptyState, ErrorCard } from "../components";
import { useConfirm } from "../components/ConfirmDialog";
import { CheatEngineBar } from "../components/CheatEngineBar";
import { CheatSwitches } from "../components/CheatSwitches";
import { CheatRepoBrowser } from "../components/CheatRepoBrowser";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { logAction } from "../lib/appLog";
import { baseName, cheatBadge, filterCheatGames, followTransfer, type CheatFilter } from "../lib/cheats";
import { isDesktopApp, pickCheatFiles } from "../lib/desktop";
import { errorText, explainReason, needsConnection, plainText, withDetails } from "../lib/errorText";
import { initials } from "../lib/games";
import { releaseAfterTransfer, releaseCopy } from "../lib/pickedFiles";
import { useTr, type Translator } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { SharePanel } from "./Share/SharePanel";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

type ListState =
  | { state: "loading" }
  | { state: "ok"; goldhen: boolean; games: CheatGame[] }
  | { state: "error"; error: unknown; connection: boolean };

/** One file being added, and how it went. */
interface AddRow {
  key: number;
  path: string;
  state: "adding" | "done" | "bad_name" | "failed";
  dest?: string;
  text?: string;
}

export default function Cheats() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_cheats")} description={tr("cheats_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <ol className="grid gap-2 sm:grid-cols-3" data-testid="cheats-steps">
            {(["cheats_step1", "cheats_step2", "cheats_step3"] as const).map((k, i) => (
              <li key={k} className="flex items-start gap-2.5 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 py-2.5 text-xs text-[var(--color-muted)]">
                <span aria-hidden className="grid h-5 w-5 shrink-0 place-items-center rounded-full bg-[image:var(--accent-fill)] text-[0.6875rem] font-semibold text-[var(--color-accent-contrast)]">
                  {i + 1}
                </span>
                <span>{tr(k)}</span>
              </li>
            ))}
          </ol>
          <CheatsView key={ps4.addr} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function addError(tr: Translator, e: unknown): Pick<AddRow, "state" | "text"> {
  if (e instanceof EngineError && e.reason === "bad_name") return { state: "bad_name", text: tr("cheats_bad_name") };
  return { state: "failed", text: tr("cheats_add_failed", { error: errorText(tr, e) }) };
}

function CheatsView({ addr }: { addr: string }) {
  const tr = useTr();
  const desktop = isDesktopApp();
  const [list, setList] = useState<ListState>({ state: "loading" });
  const [busy, setBusy] = useState(false);
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<CheatFilter>("all");
  // A game's page links here with its title ID: the list shows that game. Used up, so the search
  // can be changed after.
  const [params, setParams] = useSearchParams();
  const asked = params.get("game");
  useEffect(() => {
    if (asked === null) return;
    setQuery(asked);
    setFilter("all");
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.delete("game");
        return q;
      },
      { replace: true },
    );
  }, [asked, setParams]);
  const [rows, setRows] = useState<AddRow[]>([]);
  const [adding, setAdding] = useState(false);
  const [dragOver, setDragOver] = useState(false);
  const [notice, setNotice] = useState("");
  // A newer load wins over an older one still on its way.
  const seq = useRef(0);
  const nextKey = useRef(0);

  const load = useCallback(async () => {
    const mine = ++seq.current;
    setBusy(true);
    try {
      const l = await listCheats(addr);
      if (seq.current === mine) setList({ state: "ok", goldhen: l.goldhen, games: l.games });
    } catch (e) {
      if (seq.current === mine) setList({ state: "error", error: e, connection: needsConnection(e) });
    } finally {
      if (seq.current === mine) setBusy(false);
    }
  }, [addr]);

  useEffect(() => {
    void load();
  }, [load]);

  /** Add each file in turn: the engine checks the name and copies it; follow its transfer. */
  const addFiles = useCallback(
    async (paths: string[]) => {
      if (paths.length === 0) return;
      const fresh: AddRow[] = paths.map((path) => ({ key: nextKey.current++, path, state: "adding" }));
      setRows((r) => [...fresh, ...r]);
      setAdding(true);
      const update = (key: number, change: Partial<AddRow>) =>
        setRows((r) => r.map((x) => (x.key === key ? { ...x, ...change } : x)));
      let added = 0;
      try {
        for (const row of fresh) {
          logAction(`cheats: add ${baseName(row.path)}`);
          let transfer: string | null = null;
          try {
            const a = await addCheatFile(addr, row.path);
            transfer = a.id;
            const end = await followTransfer(a.id, () => listTransfers());
            if (end.state === "done") {
              update(row.key, { state: "done", dest: a.dest });
              added++;
            } else {
              update(row.key, {
                state: "failed",
                text: tr("cheats_add_failed", { error: plainText(tr, explainReason(end.reason, end.error)) }),
              });
            }
          } catch (e) {
            update(row.key, addError(tr, e));
          } finally {
            // A file picked on a phone was copied into the app: the copy goes once its job is over.
            if (transfer) releaseAfterTransfer(transfer, row.path);
            else releaseCopy(row.path);
          }
        }
      } finally {
        setAdding(false);
      }
      if (added > 0) void load();
    },
    [addr, load, tr],
  );

  // Files dropped on the window (desktop app).
  useEffect(() => {
    if (!desktop) return;
    let unlisten: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((event) => {
          const p = event.payload;
          if (p.type === "enter" || p.type === "over") setDragOver(true);
          else if (p.type === "leave") setDragOver(false);
          else if (p.type === "drop") {
            setDragOver(false);
            void addFiles(p.paths);
          }
        }),
      )
      .then((fn) => {
        if (gone) fn();
        else unlisten = fn;
      })
      .catch(() => {
        // No drag and drop then; the button still works.
      });
    return () => {
      gone = true;
      unlisten?.();
    };
  }, [desktop, addFiles]);

  const pick = async () => {
    setNotice("");
    try {
      void addFiles(await pickCheatFiles(tr("cheats_pick"), tr("cheats_file_filter")));
    } catch (e) {
      setNotice(withDetails(tr, "dialog_failed", e));
    }
  };

  const games = useMemo(() => (list.state === "ok" ? list.games : []), [list]);
  // The game that runs now comes first.
  const [playing, setPlaying] = useState<string | null>(null);
  const shown = useMemo(() => {
    const found = filterCheatGames(games, query, filter);
    return [...found.filter((g) => g.titleId === playing), ...found.filter((g) => g.titleId !== playing)];
  }, [games, query, filter, playing]);

  return (
    <div className="flex flex-col gap-4">
      {dragOver && (
        <div className="pointer-events-none fixed inset-0 z-30 flex items-center justify-center bg-black/40">
          <div className="surface-panel px-6 py-4 text-base font-semibold">{tr("cheats_drop_here")}</div>
        </div>
      )}

      <CheatEngineBar
        addr={addr}
        nameOf={(id) => games.find((g) => g.titleId === id)?.name}
        onPlaying={setPlaying}
        onOpen={(id) => {
          setFilter("all");
          setQuery(id);
        }}
      />

      <Card title={tr("cheats_add_title")}>
        <div className="flex flex-col gap-3">
          {desktop ? (
            <div className="flex flex-wrap gap-2">
              <Button variant="primary" onClick={() => void pick()} disabled={adding}>
                {adding ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <FilePlus className="h-4 w-4" aria-hidden />}
                {tr("cheats_pick")}
              </Button>
            </div>
          ) : (
            <AddByPath disabled={adding} onAdd={(p) => void addFiles([p])} />
          )}
          <p className="text-xs text-[var(--color-muted)]">
            {desktop ? `${tr("cheats_drop_hint")} ${tr("cheats_names_hint")}` : tr("cheats_names_hint")}
          </p>
          {notice && (
            <p role="alert" className="text-sm text-[var(--color-bad)]">
              {notice}
            </p>
          )}
          {rows.length > 0 && (
            <ul className="flex flex-col gap-1 text-sm">
              {rows.map((r) => (
                <li key={r.key} className="flex flex-col">
                  <span className="truncate font-mono" dir="ltr" title={r.path}>
                    {baseName(r.path)}
                  </span>
                  {r.state === "adding" && (
                    <span className="flex items-center gap-1.5 text-xs text-[var(--color-muted)]">
                      <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
                      {tr("cheats_adding")}
                    </span>
                  )}
                  {r.state === "done" && (
                    <span role="status" className="text-xs text-[var(--color-good)]">
                      {tr("cheats_added_to", { dest: r.dest ?? "" })}
                    </span>
                  )}
                  {(r.state === "bad_name" || r.state === "failed") && (
                    <span role="alert" className="text-xs text-[var(--color-bad)]">
                      {r.text}
                    </span>
                  )}
                </li>
              ))}
            </ul>
          )}
        </div>
      </Card>

      <CheatRepoBrowser addr={addr} onAdded={() => void load()} />

      <Card
        title={list.state === "ok" ? tr("cheats_count", { count: games.length }) : tr("cheats_list")}
        actions={
          <Button onClick={() => void load()} disabled={busy}>
            {busy ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <RefreshCw className="h-4 w-4" aria-hidden />}
            {tr("refresh")}
          </Button>
        }
      >
        {list.state === "loading" && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("cheats_reading")}
          </p>
        )}
        {list.state === "error" && (
          <ErrorCard
            error={list.error}
            onRetry={() => void load()}
            action={
              list.connection ? (
                <Link to="/connection" className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
                  {tr("open_connection")}
                </Link>
              ) : undefined
            }
          />
        )}
        {list.state === "ok" && !list.goldhen && (
          <p className="text-sm text-[var(--color-warn)]">{tr("cheats_no_goldhen")}</p>
        )}
        {list.state === "ok" && list.goldhen && games.length === 0 && (
          <EmptyState icon={Sparkles} title={tr("cheats_empty")} />
        )}

        {games.length > 0 && (
          <>
            <div className="mb-4 flex flex-wrap items-center gap-2">
              <label className="relative min-w-48 flex-1">
                <span className="sr-only">{tr("games_search")}</span>
                <Search
                  className="pointer-events-none absolute start-2.5 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]"
                  aria-hidden
                />
                <input
                  type="search"
                  className={clsx(fieldClass, "w-full ps-8")}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder={tr("games_search")}
                />
              </label>
              <select
                className={fieldClass}
                value={filter}
                onChange={(e) => setFilter(e.target.value as CheatFilter)}
                aria-label={tr("games_show")}
              >
                <option value="all">{tr("cheats_filter_all")}</option>
                <option value="mine">{tr("cheats_filter_mine")}</option>
                <option value="patch">{tr("cheats_filter_patch")}</option>
              </select>
            </div>
            {shown.length === 0 ? (
              <p className="text-sm text-[var(--color-muted)]">{tr("cheats_no_match")}</p>
            ) : (
              <ul className="flex flex-col divide-y divide-[var(--color-border)]">
                {shown.map((g) => (
                  <CheatRow key={g.titleId} addr={addr} game={g} playing={g.titleId === playing} onRemoved={() => void load()} />
                ))}
              </ul>
            )}
          </>
        )}
      </Card>
    </div>
  );
}

/** A game's page › Cheats: what the PS4 has for it, switched on and off here. */
export function GameCheats({ addr, titleId }: { addr: string; titleId: string }) {
  const tr = useTr();
  const [list, setList] = useState<ListState>({ state: "loading" });
  const load = useCallback(async () => {
    try {
      const l = await listCheats(addr);
      setList({ state: "ok", goldhen: l.goldhen, games: l.games });
    } catch (e) {
      setList({ state: "error", error: e, connection: needsConnection(e) });
    }
  }, [addr]);
  useEffect(() => {
    void load();
  }, [load]);
  const game = list.state === "ok" ? list.games.find((g) => g.titleId === titleId) : undefined;
  return (
    <Card title={tr("nav_cheats")}>
      {list.state === "loading" && (
        <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          {tr("cheats_reading")}
        </p>
      )}
      {list.state === "error" && <ErrorCard error={list.error} onRetry={() => void load()} />}
      {list.state === "ok" &&
        (game ? (
          <ul>
            <CheatRow addr={addr} game={game} onRemoved={() => void load()} />
          </ul>
        ) : (
          <div className="flex flex-col items-start gap-3">
            <p className="text-sm text-[var(--color-muted)]">{tr(list.goldhen ? "game_no_cheats" : "cheats_no_goldhen")}</p>
            <Link to={`/cheats?game=${encodeURIComponent(titleId)}`} className="chip min-h-9 px-4 text-sm">
              {tr("game_get_cheats")}
            </Link>
          </div>
        ))}
    </Card>
  );
}

function Badge({ tone, children }: { tone: "good" | "muted" | "accent"; children: string }) {
  return (
    <span
      className={clsx(
        "inline-flex items-center rounded-full px-2 py-0.5 text-xs font-medium",
        tone === "good" && "bg-[var(--color-good-soft)] text-[var(--color-good)]",
        tone === "muted" && "bg-[var(--color-surface-3)] text-[var(--color-muted)]",
        tone === "accent" && "bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]",
      )}
    >
      {children}
    </span>
  );
}

function CheatRow({ addr, game, playing, onRemoved }: { addr: string; game: CheatGame; playing?: boolean; onRemoved: () => void }) {
  const tr = useTr();
  const badge = cheatBadge(game);
  const [sharing, setSharing] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { confirm, dialog } = useConfirm();
  const remove = async () => {
    const ok = await confirm({
      title: tr("cheats_remove_title"),
      body: tr("cheats_remove_body", { name: game.name }),
      details: game.cheats.map((c) => c.file),
      danger: true,
      confirmLabel: tr("remove"),
    });
    if (!ok) return;
    setRemoving(true);
    setError(null);
    try {
      await removeCheats(addr, game.titleId);
      logAction(`cheats: removed ${game.titleId}'s`);
      onRemoved();
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setRemoving(false);
    }
  };
  return (
    <li className="flex flex-col gap-2 py-3">
      {sharing && (
        <SharePanel target={{ titleId: game.titleId, title: game.name, addr, start: "cheats" }} onClose={() => setSharing(false)} />
      )}
      <div className="flex items-center gap-3">
        <TitleIcon addr={addr} titleId={game.titleId} name={game.name} />
        <div className="min-w-0 flex-1">
          <p className="truncate text-sm font-medium" title={game.name}>
            {game.name}
          </p>
          <p className="text-xs text-[var(--color-muted)]">
            <span className="font-mono" dir="ltr">
              {game.titleId}
            </span>
            {game.version && (
              <>
                {" · "}
                {tr("cheats_installed_version", { version: game.version })}
              </>
            )}
          </p>
          <div className="mt-1 flex flex-wrap gap-1.5">
            {playing && <Badge tone="good">{tr("cheats_now_playing")}</Badge>}
            {badge?.kind === "mine" && <Badge tone="good">{tr("cheats_for_this_version")}</Badge>}
            {badge?.kind === "other" && (
              <Badge tone="muted">{tr("cheats_for_other_versions", { versions: badge.versions.join(", ") })}</Badge>
            )}
            {game.patch && <Badge tone="accent">{tr("cheats_patch")}</Badge>}
          </div>
        </div>
        <Button onClick={() => setSharing(true)} aria-label={tr("share_title_of", { name: game.name })} title={tr("share_with_friend")} data-testid="cheats-share">
          <Share2 className="h-4 w-4" aria-hidden />
          <span className="max-sm:sr-only">{tr("share_go")}</span>
        </Button>
        {game.cheats.length > 0 && (
          <Button variant="ghost" onClick={() => void remove()} disabled={removing} aria-label={`${tr("remove")}: ${game.name}`} title={tr("remove")}>
            {removing ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Trash2 className="h-4 w-4" aria-hidden />}
          </Button>
        )}
      </div>
      {error && (
        <p role="alert" className="text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
      {dialog}
      {game.cheats.length > 0 && (
        <details className="ms-13 text-sm" onToggle={(e) => setOpen(e.currentTarget.open)} data-testid="cheats-switches">
          <summary className="cursor-pointer text-[var(--color-muted)]">{tr("nav_cheats")}</summary>
          {open && <CheatSwitches addr={addr} titleId={game.titleId} name={game.name} />}
        </details>
      )}
      <details className="ms-13 text-sm">
        <summary className="cursor-pointer text-[var(--color-muted)]">{tr("cheats_files")}</summary>
        <ul className="mt-1 flex flex-col gap-0.5">
          {game.cheats.map((c) => (
            <li key={c.file} className="flex flex-wrap items-baseline gap-2">
              <span className="font-mono" dir="ltr">
                {c.file}
              </span>
              <span className={clsx("text-xs", c.matches ? "text-[var(--color-good)]" : "text-[var(--color-muted)]")}>
                {c.matches ? tr("cheats_file_this_version") : tr("cheats_file_version", { version: c.version })}
              </span>
            </li>
          ))}
          {game.patch && (
            <li className="flex flex-wrap items-baseline gap-2">
              <span className="font-mono" dir="ltr">
                {`${game.titleId}.xml`}
              </span>
              <span className="text-xs text-[var(--color-muted)]">{tr("cheats_patch_file")}</span>
            </li>
          )}
        </ul>
      </details>
    </li>
  );
}

/** The game's icon, or its initials when it has none. */
function TitleIcon({ addr, titleId, name }: { addr: string; titleId: string; name: string }) {
  const [failed, setFailed] = useState(false);
  const box = "h-10 w-10 shrink-0 overflow-hidden rounded-[var(--radius-field)] bg-[var(--color-surface-3)]";
  if (failed) {
    return (
      <span
        className={clsx(box, "flex items-center justify-center text-xs font-semibold text-[var(--color-muted)]")}
        aria-hidden
      >
        {initials(name)}
      </span>
    );
  }
  return (
    <img
      src={gameIconUrl(addr, titleId)}
      alt=""
      loading="lazy"
      decoding="async"
      onError={() => setFailed(true)}
      className={clsx(box, "object-cover")}
    />
  );
}

/** Without a file window (browser, phone): type the path of a file on the computer running the app. */
function AddByPath({ onAdd, disabled }: { onAdd: (path: string) => void; disabled: boolean }) {
  const tr = useTr();
  const [value, setValue] = useState("");
  const submit = (e: FormEvent) => {
    e.preventDefault();
    const v = value.trim();
    if (!v) return;
    onAdd(v);
    setValue("");
  };
  return (
    <form onSubmit={submit} className="flex flex-col gap-2 sm:flex-row sm:items-end">
      <label className="flex flex-1 flex-col gap-1 text-sm">
        <span className="text-[var(--color-muted)]">{tr("cheats_by_path")}</span>
        <input
          className={clsx(fieldClass, "w-full")}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          placeholder={tr("cheats_by_path_placeholder")}
          autoComplete="off"
          spellCheck={false}
          dir="ltr"
        />
      </label>
      <BrowseEngine kind="file" types={[".json", ".shn", ".mc4", ".xml"]} disabled={disabled} onPick={onAdd} />
      <Button type="submit" variant="primary" disabled={disabled || !value.trim()}>
        {tr("cheats_add")}
      </Button>
    </form>
  );
}
