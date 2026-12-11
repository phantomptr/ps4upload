import { LogOut, MonitorPlay } from "lucide-react";
import { useLocation, useNavigate } from "react-router";

import { Button } from "../components/Button";
import { useJoinPresence } from "../state/joinPresence";
import { useTr } from "../state/lang";

/** A friend's game keeps playing on other screens, with its sound: this says so. */
export function JoinBanner() {
  const tr = useTr();
  const navigate = useNavigate();
  const { pathname, search } = useLocation();
  const host = useJoinPresence((s) => s.host);
  const joined = useJoinPresence((s) => s.leave !== null);
  const leave = useJoinPresence((s) => s.leave);
  if (!joined || (pathname === "/play" && new URLSearchParams(search).get("mode") === "friend")) return null;
  return (
    <div
      className="mx-3 mt-3 rounded-[var(--radius-card)] border border-[color-mix(in_srgb,var(--color-accent)_35%,transparent)] bg-[var(--color-accent-soft)] px-4 py-2 md:mx-5"
      data-testid="join-banner"
    >
      <div className="flex flex-wrap items-center gap-3">
        <MonitorPlay size={18} className="shrink-0 text-[var(--color-accent)]" aria-hidden />
        <p className="min-w-0 flex-1 basis-[12rem] text-sm font-medium">
          {tr("join_banner_playing", { host: host ?? tr("join_host_fallback") }, `You're in ${host ?? ""}'s game`)}
        </p>
        <Button size="sm" variant="primary" onClick={() => void navigate("/play?mode=friend")}>
          {tr("rp_banner_return", undefined, "Return to it")}
        </Button>
        <Button size="sm" variant="ghost" leftIcon={<LogOut size={12} aria-hidden />} onClick={() => leave?.()} data-testid="join-banner-leave">
          {tr("join_leave", undefined, "Leave")}
        </Button>
      </div>
    </div>
  );
}
