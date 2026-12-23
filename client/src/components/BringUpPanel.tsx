/**
 * Quick bring-up on Connection, for the PS4 on show: one press runs its bring-up playlist and
 * sends the helper (state/bringUp); the playlist on connect follows when the helper answers.
 */
import { CheckCircle2, Zap } from "lucide-react";
import { Link } from "react-router";
import { isTauriEnv } from "../lib/tauriEnv";
import { AutoBringUpToggle } from "../screens/Settings/ConsoleBringUp";
import { bringUp, useBringUp } from "../state/bringUp";
import type { SavedConsole } from "../state/consoles";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useConsoleSettings } from "../state/consoleSettings";
import { useTr } from "../state/lang";
import { usePayloadPlaylists } from "../state/payloadPlaylists";
import { Button } from "./Button";
import { ErrorCard } from "./ErrorCard";
import { Spinner } from "./Spinner";

export function BringUpPanel({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const status = useBringUp((s) => s.byAddr[ps4.addr]);
  const id = useConsoleSettings(ps4.addr).bringUpPlaylist;
  const playlist = usePayloadPlaylists((s) => s.playlists.find((p) => p.id === id));
  const { light } = useConsoleRuntime(ps4.addr);
  const running = status?.kind === "running";
  return (
    <section
      aria-labelledby="bringup-title"
      className="rounded-[var(--radius-panel)] border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] p-5 shadow-[var(--edge-highlight),var(--shadow-1)]"
      data-testid="bring-up"
    >
      <header className="mb-3 flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 flex-[1_1_16rem] items-start gap-2">
          <Zap size={16} className="mt-0.5 shrink-0 text-[var(--color-accent)]" aria-hidden />
          <div className="min-w-0">
            <h2 id="bringup-title" className="text-sm font-semibold">
              {tr("bringup_title")}
            </h2>
            <p className="mt-0.5 text-xs text-[var(--color-muted)]">{tr("bringup_desc")}</p>
            <p className="mt-1 text-xs text-[var(--color-muted)]">
              {playlist ? tr("bringup_chain_with", { name: playlist.name }) : tr("bringup_chain_helper_only")}
            </p>
          </div>
        </div>
        <Button
          // Without a playlist it does what Send helper does, and that is the main button.
          variant={playlist && light === "idle" ? "primary" : "secondary"}
          size="sm"
          leftIcon={running ? <Spinner size={12} tone="inherit" /> : <Zap size={12} aria-hidden />}
          onClick={() => void bringUp(ps4.addr, ps4.name)}
          disabled={running}
        >
          {tr("bringup_run")}
        </Button>
      </header>
      {isTauriEnv() && <AutoBringUpToggle className="mb-3" addr={ps4.addr} hint={`${tr("auto_bringup_hint")} ${tr("np_untested")}`} />}
      <p className="text-xs">
        <Link to={`/settings?tab=ps4&console=${encodeURIComponent(ps4.addr)}`} className="text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
          {tr("bringup_settings_link")}
        </Link>
      </p>
      {status && (
        <div className="mt-3" role="status">
          {status.kind === "failed" ? (
            <ErrorCard title={tr("bringup_failed_title")} words={status.error} />
          ) : (
            <p
              className={`flex items-center gap-2 rounded-[var(--radius-card)] border bg-[var(--color-surface)] p-2 text-xs ${
                status.kind === "done"
                  ? "border-[color-mix(in_srgb,var(--color-good)_40%,transparent)]"
                  : "border-[color-mix(in_srgb,var(--color-accent)_40%,transparent)]"
              }`}
            >
              {status.kind === "done" ? <CheckCircle2 size={14} className="text-[var(--color-good)]" aria-hidden /> : <Spinner size={14} tone="accent" />}
              {status.kind === "done"
                ? tr("bringup_done")
                : status.phase === "playlist"
                  ? tr("bringup_phase_prehelper", { name: status.name })
                  : tr("bringup_phase_helper")}
            </p>
          )}
        </div>
      )}
    </section>
  );
}
