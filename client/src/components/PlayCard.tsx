import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { MonitorPlay, Play as PlayIcon, Users, X } from "lucide-react";

import { gameIconUrl, listGames } from "../api/engine";
import { SHARE_SCREEN_ROUTE } from "../lib/consoleRoutes";
import { recentlyPlayed, usePlayTime } from "../state/playTime";
import { usePlaySetupMarks } from "../state/playSetup";
import { useRemotePlayStore } from "../state/remotePlay";
import { useRpPairing } from "../state/rpPairing";
import { useShowLaunch } from "../state/experimental";
import { useTr } from "../state/lang";
import { useStreamLaunch } from "../screens/Play/game/streamLaunch";
import { SetupBar } from "../screens/Play/setup/SetupBar";
import { usePlaySetup } from "../screens/Play/setup/usePlaySetup";
import { Button } from "./Button";

/**
 * Home's Play card, the first thing on Home: play this console here in one press, carry on with
 * the last game, or get set up. Hidden from Home on request; nothing else on Home needs it.
 */
export function PlayCard({ addr, name }: { addr: string; name: string }) {
  const hidden = usePlaySetupMarks((s) => s.homeHidden);
  return hidden ? null : <PlayCardShown addr={addr} name={name} />;
}

function PlayCardShown({ addr, name }: { addr: string; name: string }) {
  const tr = useTr();
  const navigate = useNavigate();
  const setHidden = usePlaySetupMarks((s) => s.setHomeHidden);
  const { paired } = useRpPairing(addr);
  // Paired: nothing to watch, the card is Play.
  const setup = usePlaySetup(addr, { poll: paired === false });
  const streaming = useRemotePlayStore((s) => (s.stream && s.phase !== "ended" ? s.target : null));
  const showLaunch = useShowLaunch();
  const played = usePlayTime((s) => s.byConsole[addr]);
  const lastId = showLaunch ? (recentlyPlayed(played, 1)[0]?.titleId ?? null) : null;
  const lastName = useGameName(addr, lastId);
  const [noIcon, setNoIcon] = useState(false);
  // The card's picture: the last game's own, whether or not it can be started from here.
  const artId = recentlyPlayed(played, 1)[0]?.titleId ?? null;
  const [noArt, setNoArt] = useState<string | null>(null);

  const play = () => {
    // Asked of the Play screen, not started here: its Start has guards (a friend's game this app
    // joined is left first) that a direct start would skip.
    if (!streaming) useStreamLaunch.getState().requestStream(addr);
    void navigate("/play");
  };
  const playGame = () => {
    if (!lastId) return;
    useStreamLaunch.getState().request(addr, { titleId: lastId, titleName: lastName });
    void navigate("/play");
  };

  // The room's own page says what is missing, and starts it.
  const share = (
    <Button variant="secondary" leftIcon={<Users size={15} aria-hidden />} onClick={() => void navigate(SHARE_SCREEN_ROUTE)} data-testid="home-play-share">
      {tr("friend_share_title", undefined, "Share your screen with a friend")}
    </Button>
  );

  const { done, total } = setup.progress;
  // Until the pairing is read: the setup's button does not flash by on a PS4 that is ready.
  const ready = paired === null || setup.ready;
  const art = ready && artId && noArt !== artId ? gameIconUrl(addr, artId) : null;
  return (
    <section
      className="surface-panel play-stage"
      aria-label={tr("nav_remote_play")}
      data-testid="home-play"
      data-state={streaming ? "playing" : ready ? "ready" : "setup"}
    >
      {art && (
        <>
          <div className="play-stage-light" aria-hidden>
            <img src={art} alt="" />
          </div>
          <div className="play-stage-art" aria-hidden data-testid="home-play-art">
            <img src={art} alt="" onError={() => setNoArt(artId)} />
          </div>
        </>
      )}
      <button
        type="button"
        className="absolute end-3 top-3 rounded-full border border-[var(--glass-edge)] bg-[var(--color-float)] p-1.5 text-[var(--color-muted)] hover:text-[var(--color-text)]"
        aria-label={tr("play_home_hide", undefined, "Hide from Home")}
        title={tr("play_home_hide", undefined, "Hide from Home")}
        onClick={() => setHidden(true)}
        data-testid="home-play-hide"
      >
        <X size={14} />
      </button>
      {/* The text's own column: beside the picture when there is one. */}
      <div className={art ? "play-stage-text" : "p-5 sm:p-6"}>
      <div className="flex flex-wrap items-center gap-4 pe-8">
        <span className="grid h-12 w-12 shrink-0 place-items-center rounded-2xl bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]">
          <MonitorPlay size={24} aria-hidden />
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="font-display text-xl font-semibold tracking-[-0.02em]">{tr("nav_remote_play")}</h2>
          <p className="text-sm text-[var(--color-muted)]">
            {streaming
              ? tr("play_home_playing", { name: streaming.name || name }, `Playing ${streaming.name || name}`)
              : ready
                ? tr("home_play_ready", { name })
                : tr("home_play_pitch")}
          </p>
        </div>
      </div>

      {streaming ? (
        <div className="mt-4 flex flex-wrap gap-2">
          <Button variant="primary" leftIcon={<PlayIcon size={15} />} onClick={() => void navigate("/play")} data-testid="home-play-back">
            {tr("play_home_back", undefined, "Back to Play")}
          </Button>
          {share}
        </div>
      ) : ready ? (
        <div className="mt-4 flex flex-wrap items-center gap-3">
          <Button variant="primary" size="lg" disabled={paired === null} leftIcon={<PlayIcon size={16} />} onClick={play} data-testid="home-play-start">
            {tr("nav_play_short")}
          </Button>
          {lastId && (
            <button
              type="button"
              onClick={playGame}
              className="flex min-w-0 items-center gap-2.5 rounded-xl border border-[var(--color-border)] py-1.5 ps-1.5 pe-3 text-start hover:bg-[var(--color-surface-3)]"
              data-testid="home-play-continue"
            >
              {!noIcon && (
                <img
                  key={lastId}
                  src={gameIconUrl(addr, lastId)}
                  alt=""
                  className="h-10 w-10 shrink-0 rounded-lg object-cover"
                  onError={() => setNoIcon(true)}
                />
              )}
              <span className="min-w-0">
                <span className="block text-xs text-[var(--color-muted)]">{tr("play_home_continue", undefined, "Continue")}</span>
                <span className="block truncate text-sm font-medium">{lastName}</span>
              </span>
            </button>
          )}
          {share}
        </div>
      ) : (
        <div className="mt-4 space-y-2">
          <div className="flex items-center gap-3">
            <SetupBar done={done} total={total} color="var(--color-accent)" />
            <span className="shrink-0 text-xs text-[var(--color-muted)]">
              {tr("play_setup_progress", { done, total }, `${done} of ${total} done`)}
            </span>
          </div>
          <div className="flex flex-wrap gap-2">
            <Button variant="primary" onClick={() => void navigate("/play/setup")} data-testid="home-play-setup">
              {tr("play_setup_title", undefined, "Set up Play")}
            </Button>
            {share}
          </div>
        </div>
      )}
      </div>
    </section>
  );
}

/** An installed title's name, its ID until (and unless) the PS4's list says one. */
function useGameName(addr: string, titleId: string | null): string {
  const [got, setGot] = useState<{ of: string; name: string } | null>(null);
  useEffect(() => {
    if (!titleId) return;
    let live = true;
    listGames(addr, false, { quiet: true })
      .then((l) => {
        const name = l.find((g) => g.titleId === titleId)?.name;
        if (live && name) setGot({ of: titleId, name });
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [addr, titleId]);
  return got && got.of === titleId ? got.name : (titleId ?? "");
}
