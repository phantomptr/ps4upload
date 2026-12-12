/**
 * Activity & Logs › Tasks: copies between PS4s that other devices started, with Take over /
 * Resume here (engine remote_sends.rs). Polled while shown; nothing shows when there are none.
 * A copy's bytes go through the device that runs it, so one running elsewhere can be taken over
 * but not watched.
 */
import { useEffect, useMemo, useState } from "react";
import { Send } from "lucide-react";
import { fetchRemoteSends, startCopyTo, type RemoteSend } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { localBaseName } from "../lib/ps4Path";
import { followTransfers, useActivity } from "../state/activity";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { Button } from "./Button";

export const REMOTE_POLL_MS = 15_000;

export type ShownSend = RemoteSend & { console: string };
export type RemoteSendAction = "take" | "resume";

function hostOf(addr: string): string {
  const a = addr.trim().toLowerCase();
  const v6 = a.match(/^\[([^\]]+)\]/);
  if (v6) return v6[1];
  return a.split(":").length === 2 ? a.split(":")[0] : a;
}

/** Other devices' copies: none this engine runs or still lists (by job id), newest first. */
export function visibleRemoteSends(byConsole: Record<string, RemoteSend[]>, ownJobs: ReadonlySet<string>): ShownSend[] {
  const seen = new Set<string>();
  const out: ShownSend[] = [];
  for (const [console, sends] of Object.entries(byConsole)) {
    for (const s of sends) {
      if (s.cls === "mine" || ownJobs.has(s.txId) || seen.has(s.txId)) continue;
      seen.add(s.txId);
      out.push({ ...s, console });
    }
  }
  return out.sort((a, b) => b.updatedMs - a.updatedMs);
}

/** What a row offers. */
export function actionsFor(s: RemoteSend): RemoteSendAction[] {
  switch (s.cls) {
    case "running_elsewhere":
      return s.canTakeOver ? ["take"] : [];
    case "paused":
    case "interrupted":
      return ["resume"];
    default:
      return [];
  }
}

/** The address this app knows a PS4 by, when it has it saved; else the other device's. */
export function savedAddr(addr: string, consoles: readonly SavedConsole[]): string {
  return consoles.find((c) => hostOf(c.addr) === hostOf(addr))?.addr ?? addr;
}

export function RemoteSends({ ownJobs }: { ownJobs: ReadonlySet<string> }) {
  const tr = useTr();
  const consoles = useConsolesStore((s) => s.consoles);
  const [byConsole, setByConsole] = useState<Record<string, RemoteSend[]>>({});
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const addrs = consoles.map((c) => c.addr).join(",");

  useEffect(() => {
    let alive = true;
    const look = async () => {
      const list = addrs ? addrs.split(",") : [];
      const got = await Promise.all(
        list.map(async (a): Promise<[string, RemoteSend[] | null]> => {
          try {
            return [a, (await fetchRemoteSends(a)).sends];
          } catch {
            // A PS4 that is off (or an older helper) lists nothing: keep what it said last.
            return [a, null];
          }
        }),
      );
      if (!alive) return;
      setByConsole((prev) => {
        const next: Record<string, RemoteSend[]> = {};
        for (const [a, s] of got) next[a] = s ?? prev[a] ?? [];
        return next;
      });
    };
    void look();
    const timer = setInterval(() => void look(), REMOTE_POLL_MS);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [addrs]);

  const sends = useMemo(() => visibleRemoteSends(byConsole, ownJobs), [byConsole, ownJobs]);
  if (sends.length === 0) return null;

  const nameOf = (addr: string) => consoles.find((c) => hostOf(c.addr) === hostOf(addr))?.name || addr;
  const adopt = async (s: ShownSend) => {
    setBusy(s.txId);
    setError(null);
    logAction(`take up copy ${s.txId} into ${s.console}`);
    const from = savedAddr(s.from, consoles);
    const dest = s.dest;
    try {
      const id = await startCopyTo(from, s.src, s.console, dest, true, undefined, { jobId: s.txId });
      followTransfers(
        useActivity.getState().start("copy_to_ps4", localBaseName(s.src), { addr: s.console, fromAddr: from, detail: dest, transfers: [id] }),
        [id],
      );
      setByConsole((prev) => ({ ...prev, [s.console]: (prev[s.console] ?? []).filter((x) => x.txId !== s.txId) }));
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(null);
    }
  };

  return (
    <section className="flex flex-col gap-2" data-testid="remote-sends" aria-label={tr("remote_sends_title")}>
      <h2 className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wide text-[var(--color-muted)]">
        <Send size={14} aria-hidden />
        {tr("remote_sends_title")}
        <span>· {sends.length}</span>
      </h2>
      {error && (
        <p role="alert" className="text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
      <ul className="flex flex-col gap-2">
        {sends.map((s) => (
          <RemoteSendRow
            key={s.txId}
            send={s}
            fromName={nameOf(s.from)}
            toName={nameOf(s.console)}
            busy={busy === s.txId}
            onAction={() => void adopt(s)}
          />
        ))}
      </ul>
    </section>
  );
}

export function RemoteSendRow({
  send: s,
  fromName,
  toName,
  busy,
  onAction,
}: {
  send: ShownSend;
  fromName: string;
  toName: string;
  busy: boolean;
  onAction: (a: RemoteSendAction) => void;
}) {
  const tr = useTr();
  const name = s.ownerName || tr("remote_sends_another_device");
  const status =
    s.cls === "running_elsewhere"
      ? tr("remote_sends_running", { name })
      : s.cls === "paused"
        ? tr("remote_sends_paused", { name })
        : tr("remote_sends_stopped", { name });
  return (
    <li className="surface-panel flex flex-col gap-1 p-4 text-xs" data-testid="remote-send">
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1 truncate text-sm font-medium" dir="auto" title={s.src}>
          {localBaseName(s.src)}
        </span>
        {actionsFor(s).map((a) => (
          <Button key={a} size="sm" variant="primary" disabled={busy} onClick={() => onAction(a)} data-testid={`remote-send-${a}`}>
            {a === "take" ? tr("remote_sends_take_over") : tr("remote_sends_resume")}
          </Button>
        ))}
      </div>
      <p className="truncate text-[var(--color-muted)]" title={`${s.src} → ${s.dest}`}>
        {fromName} → {toName} ·{" "}
        <span className="font-mono" dir="ltr">
          {s.dest}
        </span>
      </p>
      <p className="flex flex-wrap gap-x-3 text-[var(--color-muted)]">
        <span>{status}</span>
        {s.bytesTotal > 0 && (
          <span dir="ltr">
            {formatBytes(s.bytesDone)} / {formatBytes(s.bytesTotal)}
          </span>
        )}
      </p>
      {s.cls === "running_elsewhere" && <p className="text-[var(--color-muted)]">{tr("remote_sends_relay_no_watch", { name })}</p>}
    </li>
  );
}
