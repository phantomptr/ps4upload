/** After an install: the game's page, and Launch where Settings › Experimental has it on (nothing is
 *  started without the press, and an open game is asked about first: lib/useGameLaunch). */
import { useEffect } from "react";
import { Link } from "react-router";
import { Play } from "lucide-react";
import { gamePageLink } from "../lib/gamesTab";
import { useGameLaunch } from "../lib/useGameLaunch";
import { useExperimental } from "../state/experimental";
import { useTr } from "../state/lang";
import { Button } from "./Button";

export function PlayInstalled({ addr, titleId, name }: { addr: string; titleId: string; name: string }) {
  const tr = useTr();
  const launchGames = useExperimental((s) => s.launchGames);
  const { launchingId, launch, dialogs } = useGameLaunch(addr);
  useEffect(() => {
    void useExperimental.getState().load();
  }, []);
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2" data-testid="install-next">
      {dialogs}
      {launchGames && (
        <Button size="sm" variant="primary" loading={launchingId !== null} leftIcon={<Play className="h-3.5 w-3.5" aria-hidden />} onClick={() => void launch({ titleId, titleName: name })}>
          {tr("games_launch")}
        </Button>
      )}
      <Link to={gamePageLink(titleId)} className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
        {tr("install_open_game")}
      </Link>
    </div>
  );
}
