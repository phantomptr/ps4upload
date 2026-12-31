import { Activity, useEffect, useMemo, useState } from "react";
import { Navigate, Route, Routes, parsePath, useLocation, useNavigate, useParams, type Location } from "react-router";
import { RootErrorBoundary } from "./components/ErrorBoundary";
import AppShell from "./layout/AppShell";
import { SelectSheet } from "./components/SelectSheet";
import { ROOMS_ROUTE } from "./layout/navItems";
import { KeptScreens, keepRecent } from "./layout/KeptScreens";
import { lazyWithReload } from "./lib/lazyWithReload";
import { startWarmingScreens } from "./lib/warmScreens";
import { recallRoute, rememberRoute, routeAfterSwitch } from "./lib/consoleRoutes";
import { arrived, destinationOf } from "./state/selectAndGo";
import { gamePageLink } from "./lib/gamesTab";
import { ConnectHub } from "./screens/ConnectHub";
import { useConsolesStore } from "./state/consoles";
import { ConsoleScope } from "./state/consoleScope";
import { isTvRoute, useTvMode } from "./state/tvMode";

/*
 * Code splitting: Home, where returning users land, is in the first download. Every other screen
 * is its own file, fetched the first time it is opened (and reloaded once if an update took the
 * old file away: lib/lazyWithReload).
 */
import Home from "./screens/Home";

const ActivityLogs = lazyWithReload(() => import("./screens/ActivityLogs"));
const Notifications = lazyWithReload(() => import("./screens/Notifications"));
const Connection = lazyWithReload(() => import("./screens/Connection"));
const Health = lazyWithReload(() => import("./screens/Health"));
const Volumes = lazyWithReload(() => import("./screens/Volumes"));
const ConsoleBackup = lazyWithReload(() => import("./screens/ConsoleBackup"));
const BugReport = lazyWithReload(() => import("./screens/BugReport"));
const GameHub = lazyWithReload(() => import("./screens/GameHub"));
const GamesScreen = lazyWithReload(() => import("./screens/Games"));
const Hardware = lazyWithReload(() => import("./screens/Hardware"));
const RemotePlay = lazyWithReload(() => import("./screens/RemotePlay"));
const PlaySetup = lazyWithReload(() => import("./screens/Play/setup"));
const PadRemote = lazyWithReload(() => import("./screens/Play/PadRemote"));
const Workshop = lazyWithReload(() => import("./screens/Workshop"));
const Saves = lazyWithReload(() => import("./screens/Saves"));
const Captures = lazyWithReload(() => import("./screens/Captures"));
const Cheats = lazyWithReload(() => import("./screens/Cheats"));
const Cleanup = lazyWithReload(() => import("./screens/Cleanup"));
const Files = lazyWithReload(() => import("./screens/Files"));
const Help = lazyWithReload(() => import("./screens/Help"));
const Devices = lazyWithReload(() => import("./screens/Devices"));
const FirstRun = lazyWithReload(() => import("./screens/FirstRun"));
const McpApi = lazyWithReload(() => import("./screens/McpApi"));
const More = lazyWithReload(() => import("./screens/More"));
const Payloads = lazyWithReload(() => import("./screens/Payloads"));
const Settings = lazyWithReload(() => import("./screens/Settings"));
const Send = lazyWithReload(() => import("./screens/Send"));
const Share = lazyWithReload(() => import("./screens/Share"));
const SharedFolders = lazyWithReload(() => import("./screens/SharedFolders"));
const Shell = lazyWithReload(() => import("./screens/Shell"));
const Thanks = lazyWithReload(() => import("./screens/Thanks"));
const Accounts = lazyWithReload(() => import("./screens/Accounts"));
const TvHome = lazyWithReload(() => import("./screens/Tv"));

// A screen's code is fetched as the pointer reaches its link: then it opens at once.
startWarmingScreens({
  "/volumes": Volumes,
  "/console-backup": ConsoleBackup,
  "/files": Files,
  "/tasks": ActivityLogs,
  "/notifications": Notifications,
  "/shell": Shell,
  "/send": Send,
  "/workshop": Workshop,
  "/games": GamesScreen,
  "/play": RemotePlay,
  "/saves": Saves,
  "/captures": Captures,
  "/share": Share,
  "/cleanup": Cleanup,
  "/cheats": Cheats,
  "/payloads": Payloads,
  "/console": Hardware,
  "/accounts": Accounts,
  "/bug-report": BugReport,
  "/settings": Settings,
  "/mcp-api": McpApi,
  "/more": More,
  "/faq": Help,
  "/thanks": Thanks,
  "/first-run": FirstRun,
  "/shared-folders": SharedFolders,
  "/tv": TvHome,
});

/** How many consoles keep their screens alive at once (the selected one included). */
const KEPT_CONSOLES = 3;
const NO_CONSOLE = "no-console";

interface Tree {
  key: string;
  id: string;
  location: Location;
}

/** Switching console keeps the page on show, now about the other PS4; or, when chosen in Settings,
 *  goes back to the page last used with it. The rule is lib/consoleRoutes. The route is remembered for
 *  the PS4 it was used with, across restarts. A switch made for a page (state/selectAndGo) lands on
 *  that page. Here, above the per-console trees: inside one, the
 *  console never changes.
 *
 *  Answers the address to show. Right after a switch that is already the one the address bar gets
 *  a moment later: the other PS4's screens must never see this one's (a game to start in it). */
function useConsoleRouteMemory(): Location {
  const location = useLocation();
  const navigate = useNavigate();
  const addr = useConsolesStore((s) => s.selected) ?? "";
  const route = location.pathname + location.search;
  // TV mode's screens are about the console picked there: a switch stays on them.
  const tvScreen = useTvMode() && isTvRoute(location.pathname);
  const [last, setLast] = useState<{ addr: string; from?: Location; to?: string }>({ addr });
  if (addr !== last.addr) {
    // A switch from one console to another (not the first console added).
    const asked = destinationOf(addr);
    const to =
      !last.addr || !addr ? null : asked !== null ? (asked === route ? null : asked) : tvScreen ? null : routeAfterSwitch(route, recallRoute(addr));
    setLast(to ? { addr, from: location, to } : { addr });
  }
  useEffect(arrived, [addr]);
  // Until the address has changed.
  const to = last.from === location ? last.to : undefined;
  useEffect(() => {
    if (to) void navigate(to, { replace: true });
    else if (addr && !tvScreen) rememberRoute(addr, route); // (the new route once it lands)
  }, [addr, route, navigate, tvScreen, to]);
  return useMemo(() => (to ? { ...location, search: "", hash: "", ...parsePath(to) } : location), [location, to]);
}

export default function App() {
  return (
    <RootErrorBoundary>
      <AppShell>
        <ConsoleTrees />
      </AppShell>
      <SelectSheet />
    </RootErrorBoundary>
  );
}

/**
 * Screen state is per console, and nothing from one PS4 should ever show against another. Each
 * console picked gets its own tree of screens. Only the picked console's tree is on show; the
 * others (the last few) stay mounted but hidden, so going to another console and back loses
 * nothing typed, opened or loaded. A hidden tree runs no effects (no timers, no requests), reads
 * its own console (ConsoleScope) and keeps the address it was last on, so a reply that arrives
 * late lands on the tree of the console that asked. Transfers and installs are unaffected: they
 * live in stores outside the screens.
 */
function ConsoleTrees() {
  const location = useConsoleRouteMemory();
  const selected = useConsolesStore((s) => s.selected);
  const saved = useConsolesStore((s) => s.consoles);
  const here = selected || NO_CONSOLE;
  // `key` is the console a tree is for; `id` names the tree itself (React's key), so the tree
  // used before any PS4 was added becomes the first PS4's: the setup steps adding it stay on show.
  const [kept, setKept] = useState<Tree[]>(() => [{ key: here, id: here, location }]);
  const [lastHere, setLastHere] = useState(here);
  // How often there was no PS4 again: the tree without one is a new one each time, never the one
  // that became a PS4 since taken off the list.
  const [blanks, setBlanks] = useState(0);
  // A PS4 taken off the list: its screens go, so that one added again at its address starts afresh.
  const [lastSaved, setLastSaved] = useState(saved);
  if (saved !== lastSaved) {
    setLastSaved(saved);
    if (kept.some((t) => gone(t, saved))) setKept((prev) => prev.filter((t) => !gone(t, saved)));
  }
  if (here !== lastHere) {
    // During render, so the tree is handed over before anything would remount it.
    setLastHere(here);
    if (here === NO_CONSOLE) setBlanks(blanks + 1);
    setKept((prev) => {
      const found = prev.find((t) => t.key === here);
      const blank = lastHere === NO_CONSOLE ? prev.find((t) => t.key === NO_CONSOLE) : undefined;
      const id = here === NO_CONSOLE ? `${NO_CONSOLE}-${blanks + 1}` : here;
      const tree = found ?? (blank ? { ...blank, key: here } : { key: here, id, location });
      return keepRecent(
        prev.filter((t) => t !== blank),
        { ...tree, location },
        KEPT_CONSOLES,
      );
    });
  }
  useEffect(() => {
    setKept((prev) => prev.map((t) => (t.key === here ? { ...t, location } : t)));
  }, [here, location]);
  const trees = kept.some((k) => k.key === here) ? kept : [...kept, { key: here, id: here, location }];
  return (
    <>
      {[...trees]
        .sort((a, b) => a.id.localeCompare(b.id))
        .map(({ key, id, location: last }) => {
          const active = key === here;
          const addr = key === NO_CONSOLE ? "" : key;
          return (
            <Activity key={id} mode={active ? "visible" : "hidden"}>
              <ConsoleScope addr={addr}>
                {/* Always given a location, so the tree keeps one shape whether shown or hidden. */}
                <AppRoutes location={active ? location : last} active={active} />
              </ConsoleScope>
            </Activity>
          );
        })}
    </>
  );
}

/** Whether a tree is for a PS4 no longer on the list. */
function gone(t: Tree, saved: readonly { addr: string }[]): boolean {
  return t.key !== NO_CONSOLE && !saved.some((c) => c.addr === t.key);
}

const SCREEN_CLASS =
  "min-h-0 flex-1 overflow-y-auto overflow-x-hidden outline-none [overscroll-behavior:contain]";

function AppRoutes({ location, active }: { location: Location; active: boolean }) {
  return (
    <Routes location={location}>
      <Route element={<KeptScreens active={active} className={SCREEN_CLASS} />}>
        <Route path="/home" element={<Home />} />
        {/* Connection: the consoles, the devices that use the PS4, and Health (the checks and the
            network) as tabs. */}
        <Route path="/connection" element={<ConnectHub consoles={<Connection />} devices={<Devices />} health={<Health />} />} />
        <Route path="/health" element={<MovedTo to="/connection" tab="health" />} />
        <Route path="/volumes" element={<Volumes />} />
        <Route path="/console-backup" element={<ConsoleBackup />} />
        <Route path="/files" element={<Files />} />
        {/* Search and Disk usage are views of Files. */}
        <Route path="/search" element={<MovedTo to="/files" set={{ view: "search" }} />} />
        <Route path="/backup" element={<MovedTo to="/files" set={{ view: "snapshots" }} />} />
        <Route path="/disk-usage" element={<MovedTo to="/files" set={{ view: "space" }} />} />
        {/* Activity & Logs: Tasks (now, history, stats), Logs and the Audit log are its tabs. */}
        <Route path="/tasks" element={<ActivityLogs />} />
        <Route path="/transfers" element={<MovedTo to="/tasks" set={{ view: "now" }} />} />
        <Route path="/activity" element={<MovedTo to="/tasks" set={{ view: "history" }} />} />
        <Route path="/logs" element={<MovedTo to="/tasks" tab="logs" />} />
        <Route path="/notifications" element={<Notifications />} />
        <Route path="/shell" element={<Shell />} />
        {/* Uploads and installs are one screen. */}
        <Route path="/send" element={<Send />} />
        <Route path="/install" element={<MovedTo to="/send" />} />
        <Route path="/upload" element={<MovedTo to="/send" />} />
        {/* Collection and Library are tabs of Games, and a game's page is under it; Make package
            is the Workshop. The old addresses still open them (saved links, old pins). */}
        <Route path="/collection" element={<MovedTo to="/games" />} />
        <Route path="/collection/:titleId" element={<ToGamePage />} />
        <Route path="/library" element={<MovedTo to="/games" />} />
        <Route path="/workshop" element={<Workshop />} />
        <Route path="/make-package" element={<MovedTo to="/workshop" />} />
        <Route path="/games" element={<GamesScreen />} />
        <Route path="/games/:titleId" element={<GameHub />} />
        <Route path="/play" element={<RemotePlay />} />
        <Route path="/play/setup" element={<PlaySetup />} />
        <Route path="/play/pad" element={<PadRemote />} />
        <Route path="/rooms" element={<Navigate to={ROOMS_ROUTE} replace />} />
        {/* Go live is a panel of Play now; old links and the palette still land on it. */}
        <Route path="/go-live" element={<Navigate to="/play?panel=go-live" replace />} />
        <Route path="/saves" element={<Saves />} />
        <Route path="/captures" element={<Captures />} />
        <Route path="/share" element={<Share />} />
        <Route path="/cleanup" element={<Cleanup />} />
        <Route path="/cheats" element={<Cheats />} />
        <Route path="/payloads" element={<Payloads />} />
        <Route path="/console" element={<Hardware />} />
        <Route path="/hardware" element={<MovedTo to="/console" />} />
        {/* What runs on the PS4 is at the end of Payloads › On the PS4. */}
        <Route path="/processes" element={<MovedTo to="/payloads" tab="ps4" set={{ open: "processes" }} />} />
        <Route path="/accounts" element={<Accounts />} />
        <Route path="/users" element={<MovedTo to="/accounts" />} />
        <Route path="/bug-report" element={<BugReport />} />
        <Route path="/settings" element={<Settings />} />
        <Route path="/mcp-api" element={<McpApi />} />
        <Route path="/more" element={<More />} />
        {/* Help is one screen: FAQ, About and What's new are its tabs. */}
        <Route path="/faq" element={<Help />} />
        <Route path="/about" element={<MovedTo to="/faq" tab="about" />} />
        <Route path="/changelog" element={<MovedTo to="/faq" tab="whats-new" />} />
        <Route path="/whats-new" element={<MovedTo to="/faq" tab="whats-new" />} />
        <Route path="/thanks" element={<Thanks />} />
        <Route path="/first-run" element={<FirstRun />} />
        <Route path="/shared-folders" element={<SharedFolders />} />
        <Route path="/sources" element={<MovedTo to="/shared-folders" />} />
        <Route path="/mesh-drive" element={<Navigate to="/shared-folders#mesh-drive" replace />} />
        <Route path="/tv" element={<TvHome />} />
        <Route path="*" element={<StartScreen />} />
      </Route>
    </Routes>
  );
}

/** An old address of a screen that moved: the new one, with the old query kept (and `tab` set
 *  when the screen became a tab). `set`: what else the query gets, where the old one does not say. */
function MovedTo({ to, tab, set = {} }: { to: string; tab?: string; set?: Record<string, string> }) {
  const { search, hash } = useLocation();
  const params = new URLSearchParams(search);
  if (tab) params.set("tab", tab);
  for (const [k, v] of Object.entries(set)) if (!params.has(k)) params.set(k, v);
  const query = params.toString();
  return <Navigate to={{ pathname: to, search: query ? `?${query}` : "", hash }} replace />;
}

/** An old `/collection/<title ID>` link: the game's page under Games. */
function ToGamePage() {
  const { titleId = "" } = useParams();
  return <Navigate to={gamePageLink(titleId)} replace />;
}

/** Where the app opens: TV mode's home when it is on, else Home once a PS4 is added, the setup
 *  steps until then. */
function StartScreen() {
  const any = useConsolesStore((s) => s.consoles.length > 0);
  const tv = useTvMode();
  if (tv) return <Navigate to="/tv" replace />;
  return <Navigate to={any ? "/home" : "/first-run"} replace />;
}
