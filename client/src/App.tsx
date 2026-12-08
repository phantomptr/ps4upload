import { Navigate, Route, Routes } from "react-router";
import AppShell from "./layout/AppShell";
import About from "./screens/About";
import Activity from "./screens/Activity";
import Connection from "./screens/Connection";
import BugReport from "./screens/BugReport";
import Changelog from "./screens/Changelog";
import Collection from "./screens/Collection";
import GameHub from "./screens/GameHub";
import Games from "./screens/Games";
import Home from "./screens/Home";
import Hardware from "./screens/Hardware";
import Install from "./screens/Install";
import Library from "./screens/Library";
import GoLive from "./screens/GoLive";
import RemotePlay from "./screens/RemotePlay";
import MakePackage from "./screens/MakePackage";
import Saves from "./screens/Saves";
import Search from "./screens/Search";
import Captures from "./screens/Captures";
import Cheats from "./screens/Cheats";
import Cleanup from "./screens/Cleanup";
import Files from "./screens/Files";
import DiskUsage from "./screens/DiskUsage";
import FAQ from "./screens/FAQ";
import FirstRun from "./screens/FirstRun";
import Logs from "./screens/Logs";
import McpApi from "./screens/McpApi";
import Payloads from "./screens/Payloads";
import Processes from "./screens/Processes";
import Settings from "./screens/Settings";
import Sources from "./screens/Sources";
import Thanks from "./screens/Thanks";
import Transfers from "./screens/Transfers";
import Users from "./screens/Users";
import TvHome from "./screens/Tv";
import { useConsolesStore } from "./state/consoles";
import { useTvMode } from "./state/tvMode";

export default function App() {
  return (
    <Routes>
      <Route element={<AppShell />}>
        <Route path="/home" element={<Home />} />
        <Route path="/connection" element={<Connection />} />
        <Route path="/files" element={<Files />} />
        <Route path="/search" element={<Search />} />
        <Route path="/transfers" element={<Transfers />} />
        <Route path="/activity" element={<Activity />} />
        <Route path="/upload" element={<Navigate to="/transfers" replace />} />
        <Route path="/collection" element={<Collection />} />
        <Route path="/collection/:titleId" element={<GameHub />} />
        <Route path="/library" element={<Library />} />
        <Route path="/make-package" element={<MakePackage />} />
        <Route path="/install" element={<Install />} />
        <Route path="/games" element={<Games />} />
        <Route path="/play" element={<RemotePlay />} />
        <Route path="/go-live" element={<GoLive />} />
        <Route path="/saves" element={<Saves />} />
        <Route path="/captures" element={<Captures />} />
        <Route path="/disk-usage" element={<DiskUsage />} />
        <Route path="/cleanup" element={<Cleanup />} />
        <Route path="/cheats" element={<Cheats />} />
        <Route path="/payloads" element={<Payloads />} />
        <Route path="/hardware" element={<Hardware />} />
        <Route path="/processes" element={<Processes />} />
        <Route path="/users" element={<Users />} />
        <Route path="/logs" element={<Logs />} />
        <Route path="/bug-report" element={<BugReport />} />
        <Route path="/settings" element={<Settings />} />
        <Route path="/mcp-api" element={<McpApi />} />
        <Route path="/about" element={<About />} />
        <Route path="/faq" element={<FAQ />} />
        <Route path="/changelog" element={<Changelog />} />
        <Route path="/thanks" element={<Thanks />} />
        <Route path="/first-run" element={<FirstRun />} />
        <Route path="/sources" element={<Sources />} />
        <Route path="/tv" element={<TvHome />} />
        <Route path="*" element={<StartScreen />} />
      </Route>
    </Routes>
  );
}

/** Where the app opens: TV mode's home when it is on, else Home once a PS4 is added, the setup
 *  steps until then. */
function StartScreen() {
  const any = useConsolesStore((s) => s.consoles.length > 0);
  const tv = useTvMode();
  if (tv) return <Navigate to="/tv" replace />;
  return <Navigate to={any ? "/home" : "/first-run"} replace />;
}
