import { useState } from "react";
import { useLocation } from "react-router";
import { ShieldCheck, X } from "lucide-react";
import { meshDevice, type MeshAsk } from "../api/mesh";
import { Button } from "../components/Button";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useConsoleStatusStore, type ConsoleLight } from "../state/consoleStatus";
import { useTr } from "../state/lang";
import { refreshMesh, useMeshStore, type ConsoleMesh } from "../state/mesh";

export interface PendingAsk {
  addr: string;
  name?: string;
  ask: MeshAsk;
}

/** Every device waiting to be let in on a saved PS4, oldest first, less the ones put off. Only
 *  from a list that is current: an old one's questions may be answered by now. */
export function pendingAsks(
  byAddr: Record<string, ConsoleMesh>,
  consoles: readonly SavedConsole[],
  later: ReadonlySet<string>,
  lightOf: (addr: string) => ConsoleLight | undefined,
): PendingAsk[] {
  const out: PendingAsk[] = [];
  for (const c of consoles) {
    const m = byAddr[c.addr];
    if (!m?.state || m.error || lightOf(c.addr) !== "up") continue;
    for (const ask of m.state.asks) {
      if (!later.has(`${c.addr}:${ask.id}`)) out.push({ addr: c.addr, name: c.name, ask });
    }
  }
  return out.sort((a, b) => a.ask.at - b.ask.at);
}

/** "Pixel wants to use Living room: Allow / Decline", over every screen (on Connection the PS4's
 *  own card asks it). */
export function ConsoleAsks() {
  const tr = useTr();
  const byAddr = useMeshStore((s) => s.byAddr);
  const consoles = useConsolesStore((s) => s.consoles);
  const lights = useConsoleStatusStore((s) => s.byAddr);
  const { pathname, search } = useLocation();
  const [later, setLater] = useState<ReadonlySet<string>>(() => new Set());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const onCard = pathname === "/connection" && new URLSearchParams(search).get("tab") !== "health";
  const all = onCard ? [] : pendingAsks(byAddr, consoles, later, (a) => lights[a]?.light);
  const first = all[0];
  if (!first) return null;
  const { ask } = first;
  const answer = async (op: "allow" | "decline") => {
    setBusy(true);
    setError("");
    logAction(`new device: ${op}`);
    try {
      await meshDevice(first.addr, op, ask.id);
      await refreshMesh(first.addr);
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="pointer-events-none fixed inset-x-3 top-[calc(var(--safe-top)_+_0.75rem)] z-50 flex justify-center md:inset-x-auto md:top-auto md:end-5 md:bottom-12">
      <div
        role="alertdialog"
        aria-labelledby="console-ask-title"
        aria-describedby="console-ask-body"
        data-testid="console-ask"
        className="surface-panel surface-float pointer-events-auto w-full max-w-md p-4 shadow-[var(--shadow-2)]"
      >
        <div className="flex items-start gap-3">
          <ShieldCheck className="mt-0.5 h-5 w-5 shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
          <div className="min-w-0 flex-1 [overflow-wrap:anywhere]">
            <p id="console-ask-title" className="text-sm font-semibold">
              {tr("cs_ask_line", {
                device: ask.name || ask.ip || tr("mesh_another_device"),
                console: first.name || tr("ps4_default_name"),
              })}
            </p>
            <p id="console-ask-body" className="mt-0.5 text-xs text-[var(--color-muted)]">
              {tr("cs_ask_body", { ip: ask.ip || "?" })}
            </p>
            {all.length > 1 && <p className="mt-1 text-xs text-[var(--color-muted)]">{tr("cs_ask_more", { count: all.length - 1 })}</p>}
            {error && (
              <p role="alert" className="error-text mt-1 text-xs text-[var(--color-bad)]">
                {error}
              </p>
            )}
          </div>
          <button
            type="button"
            onClick={() => setLater((s) => new Set(s).add(`${first.addr}:${ask.id}`))}
            aria-label={tr("cs_ask_later")}
            title={tr("cs_ask_later")}
            className="shrink-0 rounded-full p-1 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)]"
          >
            <X className="h-4 w-4" aria-hidden />
          </button>
        </div>
        <div className="mt-3 flex justify-end gap-2">
          <Button variant="ghost" disabled={busy} onClick={() => void answer("decline")}>
            {tr("cs_ask_decline")}
          </Button>
          <Button variant="primary" loading={busy} onClick={() => void answer("allow")}>
            {tr("cs_ask_allow")}
          </Button>
        </div>
      </div>
    </div>
  );
}
