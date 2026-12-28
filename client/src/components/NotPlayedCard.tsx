/**
 * Cleanup's "never seen running" notice, like the sibling app's: the installed games and apps
 * this app has not seen running on the PS4 (play time, state/playTime) are often the biggest
 * things on the drive. Shown only when there are some; Review them opens Games on them, the largest
 * first.
 */
import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { Gamepad2 } from "lucide-react";
import { listGames, type Game } from "../api/engine";
import { LARGEST_UNPLAYED_LINK } from "../lib/gamesTab";
import { usePlayed } from "../state/keptPlay";
import type { Played } from "../state/playTime";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Callout } from "./Callout";

/** The installed titles never seen running. */
export function notPlayed(games: readonly Game[], played: Record<string, Played> | undefined): Game[] {
  return games.filter((g) => !(played?.[g.titleId]?.seconds));
}

export function NotPlayedCard({ addr }: { addr: string }) {
  const tr = useTr();
  const navigate = useNavigate();
  const played = usePlayed(addr);
  const [games, setGames] = useState<Game[] | null>(null);
  useEffect(() => {
    let gone = false;
    listGames(addr, false).then(
      (g) => !gone && setGames(g),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr]);
  const count = games ? notPlayed(games, played).length : 0;
  if (count === 0) return null;
  return (
    <Callout tone="info" title={tr("cleanup_not_played_title", { count })}>
      <div className="flex flex-wrap items-center gap-3">
        <span>{tr("cleanup_not_played_body")}</span>
        <Button size="sm" leftIcon={<Gamepad2 size={12} aria-hidden />} onClick={() => navigate(LARGEST_UNPLAYED_LINK)} data-testid="cleanup-not-played">
          {tr("cleanup_not_played_review")}
        </Button>
      </div>
    </Callout>
  );
}
