import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { useNavigate } from "react-router";
import { AlertTriangle, Check } from "lucide-react";

import { rpStatus } from "../../../api/remotePlay";
import { Button } from "../../../components";
import { useTr } from "../../../state/lang";
import { SeatsNote } from "./CreateRoom";
import { readyChecks } from "./roomSetup";

/** How often the checklist reads the PS4 while it shows. */
export const READY_POLL_MS = 3000;

export interface Readiness {
  /** Read at least once. */
  read: boolean;
  /** The engine didn't answer. */
  unread: boolean;
  /** This computer is paired with the PS4 for Remote Play. */
  paired: boolean;
}

const NOT_READ: Readiness = { read: false, unread: false, paired: false };

/** Whether this computer is paired with the PS4, read every 3 s while `on` and the window shows. */
export function useRoomReadiness(host: string | null, on: boolean): Readiness {
  const [ready, setReady] = useState<Readiness & { host: string | null }>({ ...NOT_READ, host });
  const forHost = useRef(host);
  useEffect(() => {
    forHost.current = host;
  }, [host]);
  const reload = useCallback(async () => {
    if (!host) return;
    const s = await rpStatus(host, { quiet: true }).catch(() => null);
    // Another console by now: its answer is not this one's.
    if (forHost.current !== host) return;
    setReady({ host, read: true, unread: !s, paired: !!s?.registered });
  }, [host]);
  useEffect(() => {
    if (!on || !host) return;
    void reload();
    const t = window.setInterval(() => {
      if (document.visibilityState !== "hidden") void reload();
    }, READY_POLL_MS);
    return () => window.clearInterval(t);
  }, [on, host, reload]);
  return ready.host === host ? ready : NOT_READ;
}

/** One line of "What you need": ✓ or ✗, what is wrong and the one thing to do next. */
function NeedLine({ ok, text, testId, children }: { ok: boolean; text: string; testId: string; children?: ReactNode }) {
  const Icon = ok ? Check : AlertTriangle;
  return (
    <li className="space-y-1.5" data-testid={testId} data-ok={ok ? "yes" : "no"}>
      <div className="flex items-start gap-2 text-sm">
        <Icon size={16} aria-hidden className={`mt-0.5 shrink-0 ${ok ? "text-[var(--color-good)]" : "text-[var(--color-warn)]"}`} />
        <span className="min-w-0 flex-1">{text}</span>
      </div>
      {!ok && children}
    </li>
  );
}

/**
 * "What you need": Remote Play set up, and how friends play on this PS4 (each with a controller
 * of their own, or one at a time). The line ticks by itself (read every 3 s); not done, it says
 * the one thing to do. Nothing here blocks opening.
 */
export function RoomReadyChecklist({ ready, most }: { ready: Readiness; most: number }) {
  const tr = useTr();
  const navigate = useNavigate();
  if (!ready.read || ready.unread) return <p className="text-xs text-[var(--color-muted)]">…</p>;
  const c = readyChecks(ready.paired);
  return (
    <div className="space-y-3" data-testid="room-setup-checklist">
      <section className="space-y-2 rounded-lg border border-[var(--color-border)] bg-[var(--color-surface)] p-3" data-testid="room-setup-need">
        <div className="flex flex-wrap items-baseline gap-x-2">
          <h4 className="text-sm font-semibold">{tr("room_need_title", undefined, "What you need")}</h4>
          <span
            className={`text-xs font-medium ${c.left === 0 ? "text-[var(--color-good)]" : "text-[var(--color-warn)]"}`}
            data-testid="room-setup-left"
          >
            {c.left === 0 ? tr("room_need_ready", undefined, "Ready") : tr("room_need_left_one", undefined, "1 thing left")}
          </span>
        </div>
        <ul className="space-y-2.5">
          <NeedLine
            ok={c.remotePlay}
            testId="room-setup-check-rp"
            text={
              c.remotePlay
                ? tr("room_need_rp_ok", undefined, "Remote Play is set up.")
                : tr("room_need_rp_todo", undefined, "Remote Play isn't set up for this PS4. Set it up first:")
            }
          >
            <div className="ps-6">
              <Button size="sm" variant="secondary" onClick={() => void navigate("/play")} data-testid="room-setup-check-rp-go">
                {tr("room_setup_check_rp_go", undefined, "Set up Remote Play")}
              </Button>
            </div>
          </NeedLine>
        </ul>
        <div className="pt-2">
          <SeatsNote most={most} />
        </div>
      </section>
    </div>
  );
}
