/**
 * A compact row of the games last played on this PS4 (state/playTime), each opening its page.
 * The one running now is left out: the grid shows it as playing, and so is what was hidden from
 * Games (state/hiddenGames).
 */
import { useMemo, useState } from "react";
import { Link } from "react-router";
import { History, Trash2 } from "lucide-react";
import { resetPlayHistory } from "../../api/engine";
import { Button, useConfirm } from "../../components";
import { CollectionCover } from "../../components/CollectionParts";
import { logAction } from "../../lib/appLog";
import type { GridGame } from "../../lib/collectionView";
import { formatDate } from "../../lib/formatDate";
import { gamePageLink } from "../../lib/gamesTab";
import { playedFor } from "../../lib/playedFor";
import { useHiddenGamesStore } from "../../state/hiddenGames";
import { forgetKeptPlay, usePlayed } from "../../state/keptPlay";
import { useLangStore, useTr } from "../../state/lang";
import { recentlyPlayed, usePlayTime } from "../../state/playTime";

const SHOWN = 8;

export function RecentlyPlayed({ addr, games, runningId }: { addr: string; games: readonly GridGame[]; runningId: string | null }) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const list = usePlayed(addr);
  const reset = usePlayTime((s) => s.reset);
  const { confirm, dialog } = useConfirm();
  const hidden = useHiddenGamesStore((s) => s.hidden);
  const [now] = useState(() => Date.now());
  const recent = useMemo(() => {
    const byId = new Map(games.map((g) => [g.titleId, g]));
    const out = new Set(hidden);
    return recentlyPlayed(list, Object.keys(list).length)
      .filter((r) => r.titleId !== runningId && !out.has(r.titleId.toUpperCase()))
      .slice(0, SHOWN)
      .map((r) => ({ ...r, game: byId.get(r.titleId) }));
  }, [list, games, runningId, hidden]);
  if (recent.length === 0) return null;

  const when = (ms: number) => {
    const days = Math.round((ms - now) / 86_400_000);
    try {
      return new Intl.RelativeTimeFormat(lang, { numeric: "auto" }).format(days, "day");
    } catch {
      return formatDate(ms, "date", lang);
    }
  };
  const ask = async () => {
    const yes = await confirm({
      title: tr("game_activity_reset_title"),
      danger: true,
      confirmLabel: tr("game_activity_reset_confirm"),
    });
    if (!yes) return;
    reset(addr);
    // And what the engine counted, for Stats. An older one has none.
    await resetPlayHistory(addr, { quiet: true }).then(() => forgetKeptPlay(addr)).catch((e: unknown) => logAction(`play time: the engine's was not reset: ${String(e)}`));
  };
  return (
    <section className="flex flex-col gap-2" aria-label={tr("games_recently_played")} data-testid="recently-played">
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-[0.6875rem] font-semibold uppercase tracking-[0.08em] text-[var(--color-muted)]">
          <History size={12} className="shrink-0" aria-hidden />
          {tr("games_recently_played")}
        </div>
        <Button variant="ghost" size="sm" leftIcon={<Trash2 size={12} aria-hidden />} onClick={() => void ask()}>
          {tr("games_reset_play_time")}
        </Button>
      </div>
      <div className="flex gap-3 overflow-x-auto pb-1">
        {recent.map(({ titleId, played, game }) => (
          <Link
            key={titleId}
            to={gamePageLink(titleId)}
            className="surface-panel flex w-56 shrink-0 items-center gap-3 !rounded-2xl p-2 transition-colors hover:bg-[var(--color-surface)]"
          >
            <CollectionCover titleId={titleId} name={game?.name ?? titleId} addr={addr} ps4Icon className="h-11 w-11 shrink-0 rounded-xl" />
            <span className="min-w-0">
              <span className="block truncate text-sm font-semibold" dir="auto" title={game?.name ?? titleId}>
                {game?.name ?? titleId}
              </span>
              <span className="block truncate text-xs text-[var(--color-muted)]">
                {played.seconds > 0 && (
                  <>
                    <span dir="ltr">{playedFor(played.seconds)}</span> ·{" "}
                  </>
                )}
                {when(played.lastSeen)}
              </span>
            </span>
          </Link>
        ))}
      </div>
      {dialog}
    </section>
  );
}
