import { Navigate, Route, Routes } from "react-router";
import AppShell from "./layout/AppShell";
import About from "./screens/About";
import Connection from "./screens/Connection";
import BugReport from "./screens/BugReport";
import Games from "./screens/Games";
import Install from "./screens/Install";
import Library from "./screens/Library";
import RemotePlay from "./screens/RemotePlay";
import Saves from "./screens/Saves";
import Cheats from "./screens/Cheats";
import Files from "./screens/Files";
import Logs from "./screens/Logs";
import Settings from "./screens/Settings";
import Transfers from "./screens/Transfers";

export default function App() {
  return (
    <Routes>
      <Route element={<AppShell />}>
        <Route path="/connection" element={<Connection />} />
        <Route path="/files" element={<Files />} />
        <Route path="/transfers" element={<Transfers />} />
        <Route path="/upload" element={<Navigate to="/transfers" replace />} />
        <Route path="/library" element={<Library />} />
        <Route path="/install" element={<Install />} />
        <Route path="/games" element={<Games />} />
        <Route path="/play" element={<RemotePlay />} />
        <Route path="/saves" element={<Saves />} />
        <Route path="/cheats" element={<Cheats />} />
        <Route path="/logs" element={<Logs />} />
        <Route path="/bug-report" element={<BugReport />} />
        <Route path="/settings" element={<Settings />} />
        <Route path="/about" element={<About />} />
        <Route path="*" element={<Navigate to="/connection" replace />} />
      </Route>
    </Routes>
  );
}
