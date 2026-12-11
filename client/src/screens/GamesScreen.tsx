/**
 * Games: one screen with three tabs. On PS4 (what the selected PS4 has installed), Collection
 * (every game you have, one card per game) and Library (the packages in your folders). The tab is
 * in the address (`/games?tab=collection`), so a link, the sidebar and the command palette can
 * open one; a game's page is `/games/<title ID>` (screens/GameHub.tsx).
 */
import { Gamepad2, LayoutGrid, Library as LibraryIcon } from "lucide-react";
import { useSearchParams } from "react-router";
import { PageHeader, Tabs, tabId, type Tab } from "../components";
import { gamesTabOf, type GamesTab } from "../lib/gamesTab";
import { useShowLaunch } from "../state/experimental";
import { useTr } from "../state/lang";
import Collection from "./Collection";
import Games from "./Games";
import Library from "./Library";

const ID_PREFIX = "games";
const PANEL_ID = "games-panel";

export default function GamesScreen() {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const tab = gamesTabOf(params.get("tab"));
  const showLaunch = useShowLaunch();

  const tabs: Tab[] = [
    { id: "ps4", label: tr("games_tab_ps4"), icon: Gamepad2 },
    { id: "collection", label: tr("nav_collection"), icon: LayoutGrid },
    { id: "library", label: tr("nav_library"), icon: LibraryIcon },
  ];
  const description: Record<GamesTab, string> = {
    ps4: tr(showLaunch ? "games_intro" : "games_intro_view"),
    collection: tr("collection_intro"),
    library: tr("library_intro"),
  };

  const choose = (id: string) => {
    const next = new URLSearchParams(params);
    if (id === "ps4") next.delete("tab");
    else next.set("tab", id);
    setParams(next, { replace: true });
  };

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_games")} description={description[tab]} />
      <Tabs
        tabs={tabs}
        value={tab}
        onChange={choose}
        ariaLabel={tr("games_tabs")}
        idPrefix={ID_PREFIX}
        panelId={PANEL_ID}
        className="-mt-2"
      />
      <div id={PANEL_ID} role="tabpanel" aria-labelledby={tabId(ID_PREFIX, tab)}>
        {tab === "collection" ? <Collection /> : tab === "library" ? <Library /> : <Games />}
      </div>
    </div>
  );
}
