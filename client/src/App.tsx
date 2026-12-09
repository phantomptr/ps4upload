import type { ReactNode } from "react";
import { Navigate, Route, Routes, useLocation } from "react-router";
import { RootErrorBoundary, SectionErrorBoundary } from "./components/ErrorBoundary";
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
import More from "./screens/More";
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
    <RootErrorBoundary>
      <Routes>
        <Route element={<AppShell />}>
          <Route path="/home" element={<Screen path="/home"><Home /></Screen>} />
          <Route path="/connection" element={<Screen path="/connection"><Connection /></Screen>} />
          <Route path="/files" element={<Screen path="/files"><Files /></Screen>} />
          <Route path="/search" element={<Screen path="/search"><Search /></Screen>} />
          <Route path="/transfers" element={<Screen path="/transfers"><Transfers /></Screen>} />
          <Route path="/activity" element={<Screen path="/activity"><Activity /></Screen>} />
          <Route path="/upload" element={<Navigate to="/transfers" replace />} />
          <Route path="/collection" element={<Screen path="/collection"><Collection /></Screen>} />
          <Route path="/collection/:titleId" element={<Screen path="/collection/:titleId"><GameHub /></Screen>} />
          <Route path="/library" element={<Screen path="/library"><Library /></Screen>} />
          <Route path="/make-package" element={<Screen path="/make-package"><MakePackage /></Screen>} />
          {/* Make package becomes the Workshop (its own screen lands with the Games merge). */}
          <Route path="/workshop" element={<Screen path="/workshop"><MakePackage /></Screen>} />
          <Route path="/install" element={<Screen path="/install"><Install /></Screen>} />
          <Route path="/games" element={<Screen path="/games"><Games /></Screen>} />
          <Route path="/play" element={<Screen path="/play"><RemotePlay /></Screen>} />
          {/* Go live is a panel of Play now; old links and the palette still land on it. */}
          <Route path="/go-live" element={<Navigate to="/play?panel=go-live" replace />} />
          <Route path="/saves" element={<Screen path="/saves"><Saves /></Screen>} />
          <Route path="/captures" element={<Screen path="/captures"><Captures /></Screen>} />
          <Route path="/disk-usage" element={<Screen path="/disk-usage"><DiskUsage /></Screen>} />
          <Route path="/cleanup" element={<Screen path="/cleanup"><Cleanup /></Screen>} />
          <Route path="/cheats" element={<Screen path="/cheats"><Cheats /></Screen>} />
          <Route path="/payloads" element={<Screen path="/payloads"><Payloads /></Screen>} />
          <Route path="/hardware" element={<Screen path="/hardware"><Hardware /></Screen>} />
          <Route path="/processes" element={<Screen path="/processes"><Processes /></Screen>} />
          <Route path="/users" element={<Screen path="/users"><Users /></Screen>} />
          <Route path="/logs" element={<Screen path="/logs"><Logs /></Screen>} />
          <Route path="/bug-report" element={<Screen path="/bug-report"><BugReport /></Screen>} />
          <Route path="/settings" element={<Screen path="/settings"><Settings /></Screen>} />
          <Route path="/mcp-api" element={<Screen path="/mcp-api"><McpApi /></Screen>} />
          <Route path="/more" element={<Screen path="/more"><More /></Screen>} />
          <Route path="/about" element={<Screen path="/about"><About /></Screen>} />
          <Route path="/faq" element={<Screen path="/faq"><FAQ /></Screen>} />
          <Route path="/changelog" element={<Screen path="/changelog"><Changelog /></Screen>} />
          <Route path="/thanks" element={<Screen path="/thanks"><Thanks /></Screen>} />
          <Route path="/first-run" element={<Screen path="/first-run"><FirstRun /></Screen>} />
          <Route path="/sources" element={<Screen path="/sources"><Sources /></Screen>} />
          <Route path="/tv" element={<Screen path="/tv"><TvHome /></Screen>} />
          <Route path="*" element={<StartScreen />} />
        </Route>
      </Routes>
    </RootErrorBoundary>
  );
}

/** One screen, behind its own error boundary: a crash in it shows a message with Try again in its
 *  place, and the sidebar and the other screens keep working. Going to another address clears it. */
function Screen({ path, children }: { path: string; children: ReactNode }) {
  const { pathname } = useLocation();
  return (
    <SectionErrorBoundary logName={`screen ${path}`} resetKey={pathname}>
      {children}
    </SectionErrorBoundary>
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
