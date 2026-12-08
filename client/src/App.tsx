import { Navigate, Route, Routes } from "react-router";
import AppShell from "./layout/AppShell";
import Connection from "./screens/Connection";
import ComingSoon from "./screens/ComingSoon";
import Settings from "./screens/Settings";

export default function App() {
  return (
    <Routes>
      <Route element={<AppShell />}>
        <Route path="/connection" element={<Connection />} />
        <Route path="/upload" element={<ComingSoon titleKey="nav_upload" />} />
        <Route path="/files" element={<ComingSoon titleKey="nav_files" />} />
        <Route path="/games" element={<ComingSoon titleKey="nav_games" />} />
        <Route path="/settings" element={<Settings />} />
        <Route path="*" element={<Navigate to="/connection" replace />} />
      </Route>
    </Routes>
  );
}
