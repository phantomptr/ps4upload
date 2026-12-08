import { Navigate, Route, Routes } from "react-router";
import AppShell from "./layout/AppShell";
import Connection from "./screens/Connection";
import BugReport from "./screens/BugReport";
import ComingSoon from "./screens/ComingSoon";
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
        <Route path="/games" element={<ComingSoon titleKey="nav_games" />} />
        <Route path="/logs" element={<Logs />} />
        <Route path="/bug-report" element={<BugReport />} />
        <Route path="/settings" element={<Settings />} />
        <Route path="*" element={<Navigate to="/connection" replace />} />
      </Route>
    </Routes>
  );
}
