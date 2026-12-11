import { useEffect, useState, type ReactNode } from "react";
import { Camera, Gamepad2, Keyboard, Play, Search, Sparkles, Thermometer, X } from "lucide-react";

import { backupSaves, gameIconUrl, launchApp, listCheats, listGames, type CheatGame, type Game } from "../../../api/engine";
import { Spinner, useConfirm } from "../../../components";
import { errorText } from "../../../lib/errorText";
import { useTr } from "../../../state/lang";
import { ConsoleTab } from "./ConsoleTab";
import { ControlsTab } from "./ControlsTab";
import { useRunningGame } from "./runningGame";

export type GameTab = "game" | "cheats" | "console" | "controls";

/** Presses inside the panel are the panel's: never the pad's, never the stage's. */
const keep = {
  onClick: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onDoubleClick: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onPointerDown: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onPointerUp: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onPointerMove: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onKeyDown: (e: { stopPropagation(): void }) => e.stopPropagation(),
  onKeyUp: (e: { stopPropagation(): void }) => e.stopPropagation(),
};

/** The Game panel over the stream: the running game, its cheats, the console, the controls. It reads the
 *  console only while open. */
export function GamePanel({
  host,
  open,
  onClose,
  variant,
}: {
  /** The streamed console. */
  host: string | null;
  open: boolean;
  onClose: () => void;
  /** Over the picture at its right edge, a sheet over its bottom (a phone in full screen), or a
   *  card under the player (a phone's page, where the picture is too small to cover). */
  variant: "side" | "sheet" | "inline";
}) {
  const tr = useTr();
  const [tab, setTab] = useState<GameTab>("game");
  const [games, setGames] = useState<Game[] | null>(null);
  const [gamesError, setError] = useState("");
  useEffect(() => {
    if (!host || !open) return;
    let live = true;
    setGames(null);
    setError("");
    listGames(host)
      .then((list) => live && setGames(list))
      .catch((e: unknown) => live && setError(errorText(tr, e)));
    return () => {
      live = false;
    };
  }, [host, open, tr]);
  const running = useRunningGame(open ? host : null);
  // The game that was running, for "it closed".
  const [seen, setSeen] = useState<string | null>(null);
  useEffect(() => setSeen(null), [host]);
  useEffect(() => {
    if (running) setSeen(running);
  }, [running]);
  const gameName = (id: string) => games?.find((g) => g.titleId === id)?.name || id;

  // Esc closes the panel (and is not the controller's ○ while it is open).
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopPropagation();
      onClose();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [open, onClose]);

  if (!open) return null;

  const tabs: Array<{ id: GameTab; label: string; icon: ReactNode }> = [
    {
      id: "game",
      label: tr("rp_game_tab_game", undefined, "Game"),
      icon: <Gamepad2 size={14} aria-hidden />,
    },
    {
      id: "cheats",
      label: tr("rp_game_tab_cheats", undefined, "Cheats"),
      icon: <Sparkles size={14} aria-hidden />,
    },
    {
      id: "console",
      label: tr("rp_game_tab_console", undefined, "Console"),
      icon: <Thermometer size={14} aria-hidden />,
    },
    {
      id: "controls",
      label: tr("rp_game_tab_controls", undefined, "Controls"),
      icon: <Keyboard size={14} aria-hidden />,
    },
  ];

  return (
    <div
      role="dialog"
      aria-label={tr("rp_game_title", undefined, "Game")}
      data-testid="rp-game-panel"
      className={`pointer-events-auto flex flex-col overflow-hidden bg-black/85 text-white shadow-2xl ring-1 ring-white/10 ${
        variant === "inline"
          ? "max-h-[60vh] rounded-[var(--radius-card)] bg-neutral-900"
          : variant === "sheet"
            ? "absolute inset-x-0 bottom-0 z-40 max-h-[70%] rounded-t-2xl pb-[env(safe-area-inset-bottom)] backdrop-blur-md"
            : // Under the stream bar, which stays usable (the panel's own button closes it).
              "absolute bottom-0 right-0 top-[calc(max(0.75rem,env(safe-area-inset-top))+3rem)] z-40 w-[min(24rem,100%)] rounded-ss-2xl pr-[env(safe-area-inset-right)] backdrop-blur-md"
      }`}
      {...keep}
    >
      <div className="flex items-center gap-1 px-3 pb-2 pt-2">
        <div
          className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto"
          role="tablist"
          aria-label={tr("rp_game_title", undefined, "Game")}
        >
          {tabs.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={tab === t.id}
              onClick={() => setTab(t.id)}
              className={`flex h-8 shrink-0 items-center gap-1.5 rounded-full px-3 text-xs font-medium transition-colors ${
                tab === t.id ? "bg-white/20" : "hover:bg-white/10"
              }`}
              data-testid={`rp-game-tab-${t.id}`}
            >
              {t.icon}
              {t.label}
            </button>
          ))}
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label={tr("rp_phone_close", undefined, "Close")}
          className="flex h-8 w-8 items-center justify-center rounded-full hover:bg-white/15"
          data-testid="rp-game-close"
        >
          <X size={16} />
        </button>
      </div>
      <div
        className="min-h-0 flex-1 overflow-y-auto px-4 pb-4 text-sm"
        role="tabpanel"
      >
        {tab === "game" ? (
          <div className="space-y-4 py-1">
            {running ? (
              <>
                <div className="flex items-center gap-3" data-testid="rp-game-now">
                  {host && (
                    <img
                      key={running}
                      src={gameIconUrl(host, running)}
                      alt=""
                      className="h-14 w-14 shrink-0 rounded-xl bg-white/10"
                      onError={(e) => (e.currentTarget.style.visibility = "hidden")}
                    />
                  )}
                  <div className="min-w-0">
                    <div className="truncate font-semibold">{gameName(running)}</div>
                    <div className="font-mono text-xs text-white/60">{running}</div>
                  </div>
                </div>
                {host && <SnapshotSave host={host} titleId={running} />}
              </>
            ) : (
              <NoGame seen={seen} name={gameName} />
            )}
            <PlayOther games={games} error={gamesError} host={host} running={running} />
          </div>
        ) : tab === "cheats" ? (
          running && host ? (
            <GameCheats host={host} titleId={running} />
          ) : (
            <NoGame seen={seen} name={gameName} />
          )
        ) : tab === "console" ? (
          <ConsoleTab host={host} />
        ) : (
          <ControlsTab name={gameName} />
        )}
      </div>
    </div>
  );
}

function NoGame({ seen, name }: { seen: string | null; name: (id: string) => string }) {
  const tr = useTr();
  return (
    <p className="py-4 text-white/70" data-testid="rp-game-none">
      {seen ? tr("rp_game_closed", { name: name(seen) }, `${name(seen)} closed.`) : tr("rp_game_not_running", undefined, "No game is running.")}
    </p>
  );
}

/** Snapshot save now: a backup of the running game's save, taken while it plays. */
function SnapshotSave({ host, titleId }: { host: string; titleId: string }) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<{ ok: boolean; text: string } | null>(null);
  useEffect(() => setResult(null), [titleId]);
  const take = async () => {
    setBusy(true);
    setResult(null);
    try {
      await backupSaves(host, titleId);
      setResult({ ok: true, text: tr("rp_game_snap_done", undefined, "Save backed up. It is with the game's save backups.") });
    } catch (e) {
      setResult({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <section className="space-y-2">
      <button
        type="button"
        disabled={busy}
        onClick={() => void take()}
        className="flex h-9 w-full items-center justify-center gap-2 rounded-full bg-white/10 text-sm font-medium hover:bg-white/20 disabled:opacity-60"
        data-testid="rp-game-snapshot"
      >
        {busy ? <Spinner size={14} /> : <Camera size={14} aria-hidden />}
        {busy ? tr("rp_game_snap_busy", undefined, "Backing up the save…") : tr("rp_game_snap", undefined, "Snapshot save now")}
      </button>
      <p className="text-xs text-white/60">{tr("rp_game_snap_hint")}</p>
      {result && (
        <p
          className={`text-xs ${result.ok ? "text-emerald-300" : "text-amber-300"}`}
          role={result.ok ? "status" : "alert"}
          data-testid="rp-game-snapshot-result"
        >
          {result.text}
        </p>
      )}
    </section>
  );
}

/** The running game's cheat files on the PS4. They are turned on in the PS4's own cheat menu: the
 *  helper has no switches for them. */
function GameCheats({ host, titleId }: { host: string; titleId: string }) {
  const tr = useTr();
  const [game, setGame] = useState<CheatGame | null | undefined>(undefined);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    setGame(undefined);
    setError("");
    listCheats(host)
      .then((l) => live && setGame(l.games.find((g) => g.titleId === titleId) ?? null))
      .catch((e: unknown) => live && setError(errorText(tr, e)));
    return () => {
      live = false;
    };
  }, [host, titleId, tr]);
  const row = (key: string, name: string, what: string, on: boolean) => (
    <li key={key} className={`flex flex-col rounded-lg px-2 py-1.5 ${on ? "bg-white/10" : ""}`}>
      <span className="break-all text-sm">{name}</span>
      <span className="text-xs text-white/60">{what}</span>
    </li>
  );
  if (error) return <p className="py-2 text-xs text-amber-300">{error}</p>;
  if (game === undefined)
    return (
      <div className="flex justify-center py-4">
        <Spinner size={16} />
      </div>
    );
  if (!game || (game.cheats.length === 0 && !game.patch))
    return (
      <p className="py-2 text-xs text-white/70" data-testid="rp-game-cheats-none">
        {tr("rp_game_no_cheats")}
      </p>
    );
  return (
    <div className="space-y-3 py-1" data-testid="rp-game-cheats">
      <p className="text-xs text-white/70">{tr("cheats_step3")}</p>
      <ul className="grid gap-1">
        {game.cheats.map((c) =>
          row(
            c.file,
            c.file.split("/").pop() ?? c.file,
            c.matches ? tr("cheats_file_this_version") : tr("cheats_file_version", { version: c.version }),
            c.matches,
          ),
        )}
        {game.patch && row("patch", `${titleId}.xml`, tr("cheats_patch_file"), true)}
      </ul>
    </div>
  );
}

/** The PS4's games, started on this stream (one that runs is closed first, with your say-so). */
function PlayOther({
  host,
  games,
  error: gamesError,
  running,
}: {
  host: string | null;
  games: Game[] | null;
  error: string;
  running: string | null;
}) {
  const tr = useTr();
  const [launchError, setError] = useState("");
  const error = launchError || gamesError;
  const [busy, setBusy] = useState("");
  const [q, setQ] = useState("");
  const { confirm, dialog } = useConfirm();
  const k = q.trim().toLowerCase();
  const shown = (games ?? [])
    .filter((g) => g.kind === "game" && g.titleId !== running && (!k || g.name.toLowerCase().includes(k) || g.titleId.toLowerCase().includes(k)))
    .sort((a, b) => a.name.localeCompare(b.name));
  const play = async (g: Game) => {
    if (!host) return;
    const ok = await confirm({
      title: tr("games_launch_confirm", { name: g.name }),
      confirmLabel: tr("rp_start"),
    });
    if (!ok) return;
    setBusy(g.titleId);
    setError("");
    try {
      await launchApp(host, g.titleId);
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy("");
    }
  };
  return (
    <section className="space-y-2" data-testid="rp-game-play-other">
      <h3 className="text-xs font-semibold uppercase tracking-wide text-white/60">
        {running ? tr("rp_game_play_other", undefined, "Play something else") : tr("rp_game_play_one", undefined, "Play a game")}
      </h3>
      <label className="flex h-8 items-center gap-2 rounded-full bg-white/10 px-3">
        <Search size={13} className="shrink-0 text-white/60" aria-hidden />
        <input
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder={tr("rp_game_search", undefined, "Search this PS4's games")}
          className="min-w-0 flex-1 bg-transparent text-xs text-white placeholder:text-white/50 focus:outline-none"
          data-testid="rp-game-search"
        />
      </label>
      {error && (
        <p className="whitespace-pre-line text-xs text-amber-300" role="alert" data-testid="rp-game-error">
          {error}
        </p>
      )}
      {games === null ? (
        !error && (
          <div className="flex justify-center py-3">
            <Spinner size={14} />
          </div>
        )
      ) : (
        <ul className="space-y-0.5">
          {shown.map((g) => (
            <li key={g.titleId}>
              <button
                type="button"
                disabled={busy !== ""}
                onClick={() => void play(g)}
                className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-start hover:bg-white/10 disabled:opacity-50"
                data-testid="rp-game-play-title"
              >
                {host && (
                  <img
                    src={gameIconUrl(host, g.titleId)}
                    alt=""
                    loading="lazy"
                    className="h-7 w-7 shrink-0 rounded-md bg-white/10"
                    onError={(e) => (e.currentTarget.style.visibility = "hidden")}
                  />
                )}
                <span className="min-w-0 flex-1 truncate text-sm">{g.name}</span>
                {busy === g.titleId ? <Spinner size={13} /> : <Play size={13} className="shrink-0 text-white/60" aria-hidden />}
              </button>
            </li>
          ))}
          {shown.length === 0 && <li className="px-2 py-2 text-xs text-white/60">{tr("rp_game_search_none", undefined, "No game matches.")}</li>}
        </ul>
      )}
      {dialog}
    </section>
  );
}
