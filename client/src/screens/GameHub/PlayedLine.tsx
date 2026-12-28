import { useState } from "react";
import { createPortal } from "react-dom";
import { Clock } from "lucide-react";
import { formatDate } from "../../lib/formatDate";
import { playedFor } from "../../lib/playedFor";
import { useKeptPlayStore, usePlayed } from "../../state/keptPlay";
import { useTr } from "../../state/lang";
import { PlayTimeEdit } from "./PlayTimeEdit";

/** How long the game was played on this PS4, as counted or as set here, and when last. */
export function PlayedLine({ addr, titleId }: { addr: string; titleId: string }) {
  const tr = useTr();
  const played = usePlayed(addr)[titleId];
  const kept = useKeptPlayStore((s) => s.byConsole[addr]);
  const [editing, setEditing] = useState(false);
  const seconds = played?.seconds ?? 0;
  const parts = [
    seconds > 0 ? tr("game_hub_played_time", { time: playedFor(seconds) }) : "",
    played?.lastSeen ? tr("game_hub_last_played_on", { date: formatDate(played.lastSeen, "date") }) : "",
  ].filter(Boolean);
  const canSet = kept?.canSet ?? false;
  if (parts.length === 0 && !canSet) return null;
  const what = tr("play_card_title");
  const title = kept?.titles[titleId];
  return (
    <>
      <p className="mt-3 flex items-center gap-1.5 text-sm text-[var(--color-muted)]" data-testid="game-played">
        <Clock size={14} className="shrink-0" aria-hidden />
        <span className="min-w-0">{parts.length > 0 ? parts.join(" · ") : `${what}: —`}</span>
        {canSet && (
          <button
            type="button"
            onClick={() => setEditing(true)}
            aria-label={`${what}: ${tr("sources_edit")}`}
            className="shrink-0 rounded px-1 font-medium text-[var(--color-text)] underline underline-offset-2"
            data-testid="game-played-edit"
          >
            {tr("sources_edit")}
          </button>
        )}
      </p>
      {/* Outside the game's header, which would cut it off. */}
      {editing &&
        createPortal(
          <PlayTimeEdit addr={addr} titleId={titleId} shown={seconds} counted={title?.chosen ? title.secs : null} onClose={() => setEditing(false)} />,
          document.body,
        )}
    </>
  );
}
