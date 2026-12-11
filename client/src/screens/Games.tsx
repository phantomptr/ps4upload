import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import clsx from "clsx";
import { Loader2, Play, RefreshCw, Search, Square, Trash2, History } from "lucide-react";
import {
  EngineError,
  gameIconUrl,
  launchApp,
  listGames,
  needsNewerHelper,
  stopApp,
  uninstall,
  type Game,
} from "../api/engine";
import { Button } from "../components/Button";
import { ErrorCard, OpenConnectionLink } from "../components/ErrorCard";
import { SkeletonRows } from "../components/Skeleton";
import { PlayControl, type PlayState } from "../components/PlayControl";
import { GamesCheck } from "../components/GamesCheck";
import { MissingGames } from "../components/MissingGames";
import { Dialog } from "../components/Dialog";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { logAction } from "../lib/appLog";
import { errorWords, useActivity } from "../state/activity";
import { errorText, needsConnection } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { useGameLaunch } from "../lib/useGameLaunch";
import {
  filterGames,
  formatInstalled,
  initials,
  sortGames,
  type GameKindFilter,
  type GameSort,
} from "../lib/games";
import { useShowLaunch } from "../state/experimental";
import { recentlyPlayed, usePlayTime } from "../state/playTime";
import { useInstallQueue } from "../state/installQueue";
import { useLangStore, useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";
import { formatDate } from "../lib/formatDate";
import { useRunningGame } from "./Play/game/runningGame";

const fieldClass =
  "min-h-9 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

type ListState =
  | { state: "loading" }
  | { state: "ok"; games: Game[] }
  | { state: "error"; text: string; connection: boolean };

/** Launch / Stop that the engine or helper said it can't do yet. */
type Action = "launch" | "stop";

/** The PS4's games: the Games screen's first tab (screens/GamesScreen.tsx). */
export default function Games() {
  const ps4 = useSelectedConsole();
  return (
    <div className="flex flex-col gap-4">
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <GamesView key={ps4.addr} addr={ps4.addr} />
          <GamesCheck key={`c-${ps4.addr}`} addr={ps4.addr} />
          <MissingGames key={`m-${ps4.addr}`} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function GamesView({ addr }: { addr: string }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const [list, setList] = useState<ListState>({ state: "loading" });
  const [busy, setBusy] = useState(false);
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState<GameKindFilter>("all");
  const [sort, setSort] = useState<GameSort>("newest");
  const [open, setOpen] = useState<Game | null>(null);
  const [unavailable, setUnavailable] = useState<Set<Action>>(() => new Set());
  // A newer load wins over an older one still on its way.
  const seq = useRef(0);

  const load = useCallback(
    async (refresh: boolean) => {
      const mine = ++seq.current;
      setBusy(true);
      try {
        const games = await listGames(addr, refresh);
        if (seq.current === mine) setList({ state: "ok", games });
      } catch (e) {
        if (seq.current === mine)
          setList({
            state: "error",
            text: errorText(tr, e),
            connection: needsConnection(e),
          });
      } finally {
        if (seq.current === mine) setBusy(false);
      }
    },
    [addr, tr],
  );

  useEffect(() => {
    void load(false);
  }, [load]);

  // A package finished installing: the engine has read the list again, show it.
  const gamesChanged = useInstallQueue((s) => s.gamesChanged);
  const seenChange = useRef(gamesChanged);
  useEffect(() => {
    if (seenChange.current === gamesChanged) return;
    seenChange.current = gamesChanged;
    void load(false);
  }, [gamesChanged, load]);

  const games = useMemo(() => (list.state === "ok" ? list.games : []), [list]);
  const shown = useMemo(
    () => sortGames(filterGames(games, query, kind), sort, lang),
    [games, query, kind, sort, lang],
  );

  const markUnavailable = useCallback((a: Action) => {
    setUnavailable((prev) => new Set(prev).add(a));
  }, []);

  // Play and Close game on the cards, where launching is turned on (Settings › Experimental).
  const showLaunch = useShowLaunch();
  const runningId = useRunningGame(showLaunch ? addr : null);
  const nameOf = useCallback((id: string) => games.find((g) => g.titleId === id)?.name || id, [games]);
  const launcher = useGameLaunch(addr, { nameOf });
  const playState = (id: string): PlayState =>
    launcher.stoppingId === id
      ? "closing"
      : launcher.launchingId === id
        ? "starting"
        : runningId === id
          ? "running"
          : launcher.launchingId
            ? "wait"
            : "play";

  const counts = {
    all: games.length,
    game: games.filter((g) => g.kind === "game").length,
    app: games.filter((g) => g.kind === "app").length,
  };
  const totalSize = games.reduce((n, g) => n + (g.size || 0), 0);
  const kinds: { id: GameKindFilter; key: string }[] = [
    { id: "all", key: "games_filter_all" },
    { id: "game", key: "games_filter_games" },
    { id: "app", key: "games_filter_apps" },
  ];

  return (
    <section className="flex flex-col gap-4" aria-label={tr("games_list")}>
      <div className="flex flex-wrap items-center justify-end gap-2">
        <Button variant="primary" onClick={() => void load(true)} disabled={busy}>
          {busy ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <RefreshCw className="h-4 w-4" aria-hidden />}
          {tr("refresh")}
        </Button>
      </div>
      <RecentlyPlayed addr={addr} games={games} />
      {list.state === "ok" && games.length > 0 && (
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3" data-testid="games-stats">
          {[
            { label: tr("games_filter_games"), value: String(counts.game) },
            { label: tr("games_filter_apps"), value: String(counts.app) },
            { label: tr("files_col_size"), value: formatBytes(totalSize) },
          ].map((t) => (
            <div key={t.label} className="rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-4 py-3 shadow-[var(--edge-highlight),var(--shadow-1)]">
              <p className="text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)]">{t.label}</p>
              <p className="mt-1 text-xl font-semibold tabular-nums" dir="ltr">
                {t.value}
              </p>
            </div>
          ))}
        </div>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <label className="relative min-w-48 flex-1 sm:max-w-sm">
          <span className="sr-only">{tr("games_search")}</span>
          <Search
            className="pointer-events-none absolute start-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]"
            aria-hidden
          />
          <input
            type="search"
            className="min-h-10 w-full rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] ps-10 pe-4 text-sm placeholder:text-[var(--color-muted)]"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={tr("games_search")}
          />
        </label>
        <div role="group" aria-label={tr("games_show")} className="flex flex-wrap gap-2">
          {kinds.map((k) => (
            <button
              key={k.id}
              type="button"
              aria-pressed={kind === k.id}
              onClick={() => setKind(k.id)}
              className="chip min-h-9 gap-1.5 px-4 text-sm"
            >
              {tr(k.key)}
              {list.state === "ok" && <span className="text-xs text-[var(--color-muted)] tabular-nums">{counts[k.id]}</span>}
            </button>
          ))}
        </div>
        <select
          className={clsx(fieldClass, "ms-auto rounded-full")}
          value={sort}
          onChange={(e) => setSort(e.target.value as GameSort)}
          aria-label={tr("games_sort")}
        >
          <option value="newest">{tr("games_sort_newest")}</option>
          <option value="name">{tr("games_sort_name")}</option>
          <option value="size">{tr("games_sort_size")}</option>
        </select>
      </div>
      {list.state === "ok" && <p className="text-xs text-[var(--color-muted)]">{tr("games_count", { shown: shown.length, total: games.length })}</p>}

      {list.state === "loading" && (
        <div aria-busy="true" className="flex flex-col gap-2">
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("games_reading")}
          </p>
          <SkeletonRows rows={5} rowClassName="h-16" />
        </div>
      )}
      {list.state === "error" && (
        <ErrorCard
          words={list.text}
          onRetry={() => void load(true)}
          retrying={busy}
          action={list.connection ? <OpenConnectionLink /> : undefined}
        />
      )}
      {list.state === "ok" && games.length === 0 && (
        <p className="text-sm text-[var(--color-muted)]">{tr("games_empty")}</p>
      )}
      {list.state === "ok" && games.length > 0 && shown.length === 0 && (
        <p className="text-sm text-[var(--color-muted)]">
          {tr("games_no_match")}
        </p>
      )}
      {shown.length > 0 && (
        <ul className="grid grid-cols-2 gap-3 sm:grid-cols-[repeat(auto-fill,minmax(10rem,1fr))]">
          {shown.map((g) => (
            <li key={g.titleId} className="relative">
              {showLaunch && (
                // Over the cover's bottom corner, beside the card's button, not in it.
                <div className="pointer-events-none absolute inset-x-0 top-0 z-10 flex aspect-square items-end justify-end p-2">
                  <span className="pointer-events-auto">
                    <PlayControl
                      state={playState(g.titleId)}
                      title={g.name}
                      onPlay={() => void launcher.launch({ titleId: g.titleId, titleName: g.name })}
                      onStop={() => void launcher.stop({ titleId: g.titleId, titleName: g.name })}
                    />
                  </span>
                </div>
              )}
              <button
                type="button"
                onClick={() => setOpen(g)}
                className="group flex w-full flex-col overflow-hidden rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] text-start shadow-[var(--edge-highlight),var(--shadow-1)] transition-[transform,box-shadow] hover:-translate-y-0.5 hover:shadow-[var(--edge-highlight),var(--shadow-2)]"
              >
                <span className="relative block">
                  <GameIcon addr={addr} game={g} className="aspect-square w-full !rounded-none" />
                  <span className="absolute start-2 top-2 rounded-full bg-[var(--color-ps4-soft)] px-2 py-0.5 text-[0.625rem] font-semibold text-[var(--color-ps4)] backdrop-blur">
                    {g.kind === "app" ? tr("games_kind_app") : "PS4"}
                  </span>
                </span>
                <span className="flex flex-col gap-0.5 p-3">
                  <span className="line-clamp-2 text-sm font-medium leading-snug" title={g.name}>
                    {g.name}
                  </span>
                  <span className="text-xs text-[var(--color-muted)]" dir="ltr">
                    {[g.version, formatBytes(g.size)].filter(Boolean).join(" · ")}
                  </span>
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}

      {launcher.dialogs}
      {open && (
        <GameDetails
          addr={addr}
          game={open}
          locale={lang}
          unavailable={unavailable}
          onUnavailable={markUnavailable}
          onClose={() => setOpen(null)}
          onUninstalled={() => {
            setOpen(null);
            void load(true);
          }}
        />
      )}
    </section>
  );
}

/** The title's icon, or its initials when it has none (or it can't be loaded). */
function GameIcon({
  addr,
  game,
  className,
}: {
  addr: string;
  game: Game;
  className?: string;
}) {
  const [failed, setFailed] = useState(false);
  const box = clsx(
    "overflow-hidden rounded-[var(--radius-field)] bg-[var(--color-surface-3)]",
    className,
  );
  if (failed) {
    return (
      <span
        className={clsx(
          box,
          "flex items-center justify-center text-2xl font-semibold text-[var(--color-muted)]",
        )}
        aria-hidden
      >
        {initials(game.name)}
      </span>
    );
  }
  return (
    <img
      src={gameIconUrl(addr, game.titleId)}
      alt=""
      loading="lazy"
      decoding="async"
      onError={() => setFailed(true)}
      className={clsx(box, "object-cover")}
    />
  );
}

type ActionState =
  | { state: "idle" }
  | { state: "confirm_stop" }
  | { state: "confirm_launch" }
  | { state: "confirm_uninstall" }
  | { state: "working"; action: Action | "uninstall" }
  | { state: "done"; text: string }
  | { state: "error"; text: string; connection: boolean };

function GameDetails({
  addr,
  game,
  locale,
  unavailable,
  onUnavailable,
  onClose,
  onUninstalled,
}: {
  addr: string;
  game: Game;
  locale: string;
  unavailable: Set<Action>;
  onUnavailable: (a: Action) => void;
  onClose: () => void;
  onUninstalled: () => void;
}) {
  const tr = useTr();
  const [s, setS] = useState<ActionState>({ state: "idle" });
  const working = s.state === "working";
  const showLaunch = useShowLaunch();

  const removeGame = async () => {
    setS({ state: "working", action: "uninstall" });
    logAction(`games: uninstall ${game.titleId}`);
    const { start, finish } = useActivity.getState();
    const act = start("uninstall", game.name || game.titleId, { addr, detail: game.titleId, totalBytes: game.size || undefined });
    try {
      await uninstall(addr, game.titleId, "game");
    } catch (e) {
      // Not installed anymore is what was asked for.
      if (!(e instanceof EngineError && e.reason === "not_found")) {
        finish(act, "failed", { error: errorWords(e) });
        setS({ state: "error", text: errorText(tr, e), connection: needsConnection(e) });
        return;
      }
    }
    finish(act, "done");
    onUninstalled();
  };

  const run = async (action: Action) => {
    setS({ state: "working", action });
    logAction(
      action === "launch"
        ? `games: launch ${game.titleId}`
        : "games: close the running game",
    );
    try {
      if (action === "launch") await launchApp(addr, game.titleId);
      else await stopApp(addr);
      setS({
        state: "done",
        text: tr(action === "launch" ? "games_launched" : "games_stopped"),
      });
    } catch (e) {
      if (needsNewerHelper(e)) {
        onUnavailable(action);
        setS({ state: "idle" });
      } else {
        setS({
          state: "error",
          text: errorText(tr, e),
          connection: needsConnection(e),
        });
      }
    }
  };

  const rows: [string, string, boolean?][] = [
    [tr("games_title_id"), game.titleId, true],
    [tr("games_content_id"), game.contentId || "—", true],
    [tr("games_version"), game.version || "—", true],
    [tr("games_size"), formatBytes(game.size), true],
    [
      tr("games_installed"),
      game.installedAt ? formatInstalled(game.installedAt, locale) : "—",
    ],
    [
      tr("games_location"),
      tr(
        game.location === "extended"
          ? "games_location_extended"
          : "games_location_internal",
      ),
    ],
    [
      tr("games_kind"),
      tr(game.kind === "app" ? "games_kind_app" : "games_kind_game"),
    ],
  ];

  return (
    <Dialog title={game.name} onClose={onClose}>
      <div className="flex max-h-[70vh] flex-col gap-4 overflow-y-auto">
        <div className="flex items-start gap-4">
          <GameIcon addr={addr} game={game} className="h-28 w-28 shrink-0" />
          <dl className="grid min-w-0 grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm">
            {rows.map(([label, value, ltr]) => (
              <div key={label} className="contents">
                <dt className="text-[var(--color-muted)]">{label}</dt>
                <dd
                  className={clsx(
                    "min-w-0 break-all",
                    ltr && "font-mono text-xs leading-5",
                  )}
                  dir={ltr ? "ltr" : undefined}
                >
                  {value}
                </dd>
              </div>
            ))}
          </dl>
        </div>

        <section>
          <h3 className="mb-1 text-sm font-semibold">{tr("games_add_ons")}</h3>
          {game.addOns.length === 0 ? (
            <p className="text-sm text-[var(--color-muted)]">
              {tr("games_no_add_ons")}
            </p>
          ) : (
            <ul className="flex flex-col gap-1 text-sm">
              {game.addOns.map((a) => (
                <li key={a.contentId || a.title}>
                  <span>{a.title || a.contentId}</span>
                  {a.title && a.contentId && (
                    <span
                      className="block font-mono text-xs text-[var(--color-muted)]"
                      dir="ltr"
                    >
                      {a.contentId}
                    </span>
                  )}
                </li>
              ))}
            </ul>
          )}
        </section>

        {!showLaunch ? null : s.state === "confirm_stop" || s.state === "confirm_launch" ? (
          <div
            role="alertdialog"
            aria-label={tr(s.state === "confirm_launch" ? "games_launch" : "games_stop")}
            className="flex flex-col gap-3 rounded-[var(--radius-field)] border border-[var(--color-warn)] bg-[var(--color-warn-soft)] p-3"
          >
            <p className="text-sm">
              {s.state === "confirm_launch"
                ? tr("games_launch_confirm", { name: game.name || game.titleId })
                : tr("games_stop_confirm")}
            </p>
            <p className="text-sm font-medium">{tr("games_experimental_warning")}</p>
            <div className="flex flex-wrap justify-end gap-2">
              <Button onClick={() => setS({ state: "idle" })}>
                {tr("cancel")}
              </Button>
              <Button
                variant={s.state === "confirm_launch" ? "primary" : "danger"}
                onClick={() => void run(s.state === "confirm_launch" ? "launch" : "stop")}
              >
                {tr(s.state === "confirm_launch" ? "games_launch_yes" : "games_stop_yes")}
              </Button>
            </div>
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            <div className="flex flex-wrap gap-2">
              <Button
                variant="primary"
                onClick={() => setS({ state: "confirm_launch" })}
                disabled={working || unavailable.has("launch")}
              >
                {working && s.action === "launch" ? (
                  <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
                ) : (
                  <Play className="h-4 w-4" aria-hidden />
                )}
                {tr("games_launch")}
              </Button>
              <Button
                variant="danger"
                onClick={() => setS({ state: "confirm_stop" })}
                disabled={working || unavailable.has("stop")}
              >
                {working && s.action === "stop" ? (
                  <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
                ) : (
                  <Square className="h-4 w-4" aria-hidden />
                )}
                {tr("games_stop")}
              </Button>
            </div>
            {unavailable.size > 0 && (
              <p className="text-sm text-[var(--color-muted)]">
                {tr("games_needs_newer_helper")}
              </p>
            )}
          </div>
        )}

        {s.state === "done" && (
          <p role="status" className="text-sm text-[var(--color-good)]">
            {s.text}
          </p>
        )}
        {s.state === "error" && (
          <ErrorCard words={s.text} action={s.connection ? <OpenConnectionLink onClick={onClose} /> : undefined} />
        )}

        {s.state === "confirm_uninstall" && (
          <div className="flex flex-col gap-3 rounded-[var(--radius-field)] border border-[var(--color-border)] p-3">
            <p className="text-sm">{tr("games_uninstall_confirm", { name: game.name })}</p>
            <div className="flex flex-wrap justify-end gap-2">
              <Button onClick={() => setS({ state: "idle" })}>{tr("cancel")}</Button>
              <Button variant="danger" onClick={() => void removeGame()}>
                {tr("games_uninstall_yes")}
              </Button>
            </div>
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2">
          {s.state !== "confirm_uninstall" ? (
            <Button
              variant="danger"
              onClick={() => setS({ state: "confirm_uninstall" })}
              disabled={working}
            >
              {working && s.action === "uninstall" ? (
                <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
              ) : (
                <Trash2 className="h-4 w-4" aria-hidden />
              )}
              {tr("games_uninstall")}
            </Button>
          ) : (
            <span />
          )}
          <Button variant="ghost" onClick={onClose}>
            {tr("games_close_details")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

/** Hours and minutes played ("5h 19m", "12m"). */
function playedFor(seconds: number): string {
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  return h > 0 ? `${h}h ${m}m` : `${m}m`;
}

/** The games played last on this PS4 (state/playTime), with their play time and when. */
function RecentlyPlayed({ addr, games }: { addr: string; games: Game[] }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const list = usePlayTime((s) => s.byConsole[addr]);
  const reset = usePlayTime((s) => s.reset);
  const [now] = useState(() => Date.now());
  const recent = recentlyPlayed(list);
  if (recent.length === 0) return null;
  const when = (ms: number) => {
    const days = Math.round((ms - now) / 86_400_000);
    try {
      return new Intl.RelativeTimeFormat(lang, { numeric: "auto" }).format(days, "day");
    } catch {
      return formatDate(ms, "date", lang);
    }
  };
  return (
    <section aria-labelledby="games-recent" className="flex flex-col gap-2" data-testid="games-recent">
      <div className="flex items-center justify-between gap-2">
        <h2 id="games-recent" className="flex items-center gap-1.5 text-[0.6875rem] font-medium uppercase tracking-[0.08em] text-[var(--color-muted)]">
          <History size={12} aria-hidden />
          {tr("games_recently_played")}
        </h2>
        <button type="button" onClick={() => reset(addr)} className="text-xs text-[var(--color-muted)] hover:text-[var(--color-text)]">
          {tr("games_reset_play_time")}
        </button>
      </div>
      <ul className="flex flex-wrap gap-2">
        {recent.map(({ titleId, played }) => {
          const g = games.find((x) => x.titleId === titleId);
          return (
            <li key={titleId} className="flex min-w-0 max-w-[16rem] items-center gap-3 rounded-[var(--radius-card)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-2 pe-4">
              {g ? <GameIcon addr={addr} game={g} className="h-10 w-10 shrink-0" /> : <span className="h-10 w-10 shrink-0 rounded-[var(--radius-field)] bg-[var(--color-surface-3)]" />}
              <span className="min-w-0">
                <span className="block truncate text-sm font-medium" dir="auto">{g?.name ?? titleId}</span>
                <span className="block truncate text-xs text-[var(--color-muted)]">
                  <span dir="ltr">{playedFor(played.seconds)}</span> · {when(played.lastSeen)}
                </span>
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

