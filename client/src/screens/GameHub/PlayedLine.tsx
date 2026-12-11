import { Clock } from "lucide-react";
import { formatDate } from "../../lib/formatDate";
import { playedFor } from "../../lib/playedFor";
import { useTr } from "../../state/lang";
import { usePlayTime } from "../../state/playTime";

/** How long the game was seen played on this PS4, and when last; nothing when it never was. */
export function PlayedLine({ addr, titleId }: { addr: string; titleId: string }) {
  const tr = useTr();
  const played = usePlayTime((s) => s.byConsole[addr]?.[titleId]);
  if (!played) return null;
  const parts = [
    played.seconds > 0 ? tr("game_hub_played_time", { time: playedFor(played.seconds) }) : "",
    played.lastSeen ? tr("game_hub_last_played_on", { date: formatDate(played.lastSeen, "date") }) : "",
  ].filter(Boolean);
  if (parts.length === 0) return null;
  return (
    <p className="mt-3 flex items-center gap-1.5 text-sm text-[var(--color-muted)]" data-testid="game-played">
      <Clock size={14} className="shrink-0" aria-hidden />
      <span className="min-w-0">{parts.join(" · ")}</span>
    </p>
  );
}
