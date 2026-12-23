/**
 * Games: one grid, every game once (screens/Games/Grid.tsx): the packages on this computer and on
 * saved servers, and what the selected PS4 has installed. Its filters narrow it to what is or
 * isn't on that PS4; a game opens its page (screens/GameHub.tsx), which holds every action for
 * every copy. Links to the tabs the grid replaced open it, filtered to what they listed.
 */
import { useEffect } from "react";
import { useSearchParams } from "react-router";
import { GamesCheck } from "../../components/GamesCheck";
import { MissingGames } from "../../components/MissingGames";
import { PageHeader } from "../../components";
import { legacyGamesLink } from "../../lib/gamesTab";
import { useGamesView } from "../../state/gamesView";
import { useTr } from "../../state/lang";
import { useSelectedConsole } from "../../state/selectedConsole";
import { GamesGrid } from "./Grid";
import { Ps4Packages } from "./Ps4Packages";

export default function GamesScreen() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  const [params, setParams] = useSearchParams();

  useEffect(() => {
    const { filter, sort, strip } = legacyGamesLink(params);
    if (filter) useGamesView.getState().set({ consoleFilter: filter });
    // For this visit: the order kept on this device stays the person's own.
    if (sort) useGamesView.setState({ sort });
    if (!strip) return;
    const next = new URLSearchParams(params);
    for (const k of ["tab", "unplayed", "console", "sort"]) next.delete(k);
    setParams(next, { replace: true });
  }, [params, setParams]);

  return (
    <div className="app-page flex min-h-full flex-col">
      <PageHeader title={tr("nav_games")} description={tr("games_grid_description2")} />
      <GamesGrid key={ps4?.addr ?? ""} addr={ps4?.addr} />
      {ps4 && (
        <div className="mt-6 flex flex-col gap-4">
          <Ps4Packages key={`p-${ps4.addr}`} addr={ps4.addr} />
          <GamesCheck key={`c-${ps4.addr}`} addr={ps4.addr} />
          <MissingGames key={`m-${ps4.addr}`} addr={ps4.addr} />
        </div>
      )}
    </div>
  );
}
