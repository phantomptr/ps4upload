import { useEffect, useRef, useState } from "react";
import { Power } from "lucide-react";
import clsx from "clsx";
import { cheatsStatus, setCheatsEnabled, type CheatsStatus } from "../api/cheatsLive";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Button } from "./Button";

/** How often the running game is read while the page is on show. */
const POLL_MS = 8000;

/** Cheats: the cheat engine's switch, and the game that runs now. Nothing from a helper that does
 *  not know (an older one). */
export function CheatEngineBar({
  addr,
  nameOf,
  onPlaying,
  onOpen,
}: {
  addr: string;
  nameOf: (titleId: string) => string | undefined;
  /** The game in front, when it changes. */
  onPlaying: (titleId: string | null) => void;
  /** Show that game in the list. */
  onOpen: (titleId: string) => void;
}) {
  const tr = useTr();
  const [status, setStatus] = useState<CheatsStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const told = useRef(onPlaying);
  useEffect(() => {
    told.current = onPlaying;
  });

  useEffect(() => {
    let live = true;
    let timer = 0;
    const look = async () => {
      const s = document.hidden ? null : await cheatsStatus(addr, { quiet: true }).catch(() => null);
      if (!live) return;
      if (s) {
        setStatus(s);
        told.current(s.titleId);
      }
      timer = window.setTimeout(() => void look(), POLL_MS);
    };
    void look();
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [addr]);

  if (!status?.supported) return null;
  const playing = status.titleId;

  const turn = async () => {
    setBusy(true);
    setError("");
    try {
      await setCheatsEnabled(addr, !status.enabled);
      setStatus(await cheatsStatus(addr));
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      data-testid="cheat-engine-bar"
      className={clsx(
        "flex flex-wrap items-center gap-3 rounded-[var(--radius-field)] border px-4 py-3",
        status.enabled
          ? "border-[var(--color-good)]/40 bg-[var(--color-good)]/5"
          : "border-[var(--color-border)] bg-[var(--color-surface-2)]",
      )}
    >
      <Power size={18} aria-hidden className={status.enabled ? "text-[var(--color-good)]" : "text-[var(--color-muted)]"} />
      <div className="min-w-0 flex-1 basis-[12rem]">
        <p className="text-sm font-medium">{tr(status.enabled ? "cheats_engine_on" : "cheats_engine_off")}</p>
        <p className="text-xs text-[var(--color-muted)]">{tr(status.enabled ? "cheats_engine_on_hint" : "cheats_engine_off_hint")}</p>
        {playing && status.held && <p className="mt-1 text-xs text-[var(--color-warn)]">{tr("cheats_held")}</p>}
        {error && (
          <p role="alert" className="mt-1 text-xs text-[var(--color-bad)]">
            {error}
          </p>
        )}
      </div>
      {playing && (
        <button
          type="button"
          onClick={() => onOpen(playing)}
          className="min-w-0 rounded-[var(--radius-field)] px-2 py-1 text-start hover:bg-[var(--color-surface-3)]"
        >
          <span className="block text-[11px] text-[var(--color-muted)]">{tr("cheats_now_playing")}</span>
          <span className="block max-w-[14rem] truncate text-sm font-medium" dir="auto">
            {nameOf(playing) ?? playing}
          </span>
        </button>
      )}
      <Button size="sm" loading={busy} onClick={() => void turn()}>
        {tr(status.enabled ? "cheats_engine_turn_off" : "cheats_engine_turn_on")}
      </Button>
    </div>
  );
}
