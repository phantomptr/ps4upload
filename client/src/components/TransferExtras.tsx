/**
 * What a transfer's row on Transfers says beyond its progress: what holds a running upload back
 * ("Limited by: network"), a hint when it stays slow, its time left split into sending and the
 * PS4 writing, its files, and "Mirror now" (the same upload to the other PS4s).
 */
import { useEffect, useState } from "react";
import { useNavigate } from "react-router";
import { Stethoscope, X } from "lucide-react";
import {
  createArchiveTransfer,
  createTransfer,
  setTransferSettings,
  transferFiles,
  type Bottleneck,
  type Transfer,
} from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes, formatDuration, formatSpeed } from "../lib/format";
import { localBaseName } from "../lib/ps4Path";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { etaParts, slowCause, type SlowCause } from "../lib/slowHint";
import { errorWords, followTransfers, useActivity } from "../state/activity";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";
import { useUploadSettings } from "../state/uploadSettings";
import { Button } from "./Button";

const CAUSE_KEY: Record<Bottleneck, string> = {
  network: "bottleneck_network",
  source: "bottleneck_source_v2",
  disk: "bottleneck_disk",
  workers: "bottleneck_workers",
  memory: "bottleneck_memory",
};

/** "Limited by: network", one line. Nothing without a cause. */
export function BottleneckLine({ cause }: { cause: Bottleneck | undefined }) {
  const tr = useTr();
  if (!cause) return null;
  return (
    <p className="text-xs text-[var(--color-muted)]" data-testid="bottleneck-line">
      {tr("upload_bottleneck_label", { cause: tr(CAUSE_KEY[cause]) })}
    </p>
  );
}

/** Dismissed until this time (ms), on this device only. */
const DISMISS_KEY = "ps4upload.slow_hint.dismissed_until";
const DISMISS_FOR_MS = 7 * 24 * 60 * 60_000;

function dismissedNow(): boolean {
  const until = Number(safeGetItem(DISMISS_KEY) ?? 0);
  return Number.isFinite(until) && until > Date.now();
}

const HINT_KEY: Record<SlowCause, string> = {
  network: "netdoctor.hint.untested",
  hundred: "netdoctor.hint.hundred",
  source: "netdoctor.hint.cause_source",
  disk: "transfer_slow_cause_disk",
  workers: "transfer_slow_cause_workers",
  cap: "netdoctor.hint.cause_cap_v2",
};

/** A running upload well below what the link should carry, for half a minute: one quiet line on
 *  what holds it back (the transfer's own measure, or the speed limit), with the network check a
 *  click away. Dismissed for a week with one click; a speed limit holding it back is always said,
 *  with the way to remove it. */
export function SlowTransferHint({ t }: { t: Transfer }) {
  const tr = useTr();
  const navigate = useNavigate();
  const capMbps = useUploadSettings((s) => s.capMbps);
  const loadCap = useUploadSettings((s) => s.load);
  const [dismissed, setDismissed] = useState(dismissedNow);
  const [since, setSince] = useState<number | null>(null);
  const [now, setNow] = useState(0);
  const slowNow = slowCause({ bytesPerSec: t.speedBps, bottleneck: t.bottleneck, sustainedMs: Infinity, capMbps }) !== null;
  // The list is asked again every second or so while this runs; the clock is read then.
  useEffect(() => {
    const at = Date.now();
    setNow(at);
    setSince((s) => (slowNow ? (s ?? at) : null));
  }, [slowNow, t.speedBps]);
  if (t.state !== "running") return null;
  const cause = slowCause({
    bytesPerSec: t.speedBps,
    bottleneck: t.bottleneck,
    sustainedMs: since === null ? 0 : now - since,
    capMbps,
  });
  if (!cause || (dismissed && cause !== "cap")) return null;
  const speed = formatSpeed(t.speedBps);
  const cap = capMbps ? (Number.isInteger(capMbps) ? String(capMbps) : capMbps.toFixed(1)) : "";
  const because = tr(HINT_KEY[cause], { speed, cap });
  const lead = cause === "network" || cause === "hundred" ? null : tr("netdoctor.hint.runs_at", { speed });
  return (
    <div
      className="flex flex-wrap items-center gap-2 rounded-[var(--radius-field)] border border-[var(--color-border)] px-3 py-2 text-xs"
      data-testid="slow-transfer-hint"
      data-cause={cause}
      role="status"
    >
      <Stethoscope size={12} aria-hidden className="shrink-0 text-[var(--color-muted)]" />
      <span className="min-w-0 flex-[1_1_14rem] text-[var(--color-muted)]">{lead ? `${lead} ${because}` : because}</span>
      {cause === "cap" && (
        <button
          type="button"
          className="font-medium text-[var(--color-accent-bright)] hover:underline"
          data-testid="slow-transfer-hint-remove-cap"
          onClick={() => {
            void setTransferSettings(null).then(() => loadCap(), () => undefined);
          }}
        >
          {tr("bandwidth_cap_clear")}
        </button>
      )}
      <button
        type="button"
        className="font-medium text-[var(--color-accent-bright)] hover:underline"
        onClick={() => navigate("/connection?tab=health&focus=network")}
        data-testid="slow-transfer-hint-open"
      >
        {tr("netdoctor.hint.open")}
      </button>
      <button
        type="button"
        className="rounded p-0.5 text-[var(--color-muted)] hover:text-[var(--color-text)]"
        aria-label={tr("netdoctor.hint.dismiss")}
        title={tr("netdoctor.hint.dismiss")}
        onClick={() => {
          safeSetItem(DISMISS_KEY, String(Date.now() + DISMISS_FOR_MS));
          setDismissed(true);
        }}
      >
        <X size={12} aria-hidden />
      </button>
    </div>
  );
}

/** A running upload's time left: sending, the PS4 writing what it received, and both. */
export function EtaBreakdown({ t }: { t: Transfer }) {
  const tr = useTr();
  if (t.state !== "running") return null;
  const eta = etaParts(t);
  if (!eta) return null;
  return (
    <dl className="flex flex-wrap gap-x-4 gap-y-0.5 text-xs text-[var(--color-muted)]" data-testid="eta-breakdown">
      <div className="flex gap-1">
        <dt>{tr("upload_eta_row_transfer")}</dt>
        <dd className="tabular-nums">≈ {formatDuration(eta.transfer)}</dd>
      </div>
      <div className="flex gap-1">
        <dt>{tr("upload_eta_row_commit")}</dt>
        <dd className="tabular-nums">≈ {formatDuration(eta.commit)}</dd>
      </div>
      <div className="flex gap-1 font-medium text-[var(--color-text)]">
        <dt>{tr("upload_eta_row_total")}</dt>
        <dd className="tabular-nums">≈ {formatDuration(eta.total)}</dd>
      </div>
    </dl>
  );
}

/** An upload's files under its progress bar (Settings › Uploads › Show the file list during
 *  uploads), for a folder from this computer. */
export function TransferFileList({ t }: { t: Transfer }) {
  const tr = useTr();
  const show = useUploadSettings((s) => s.showTransferFiles);
  const [list, setList] = useState<{ files: { path: string; size: number }[]; more: boolean } | null>(null);
  const wanted = show && t.filesTotal > 1 && !t.archive && !t.fromAddr && t.state !== "cancelled";
  useEffect(() => {
    if (!wanted) return;
    let alive = true;
    transferFiles(t.id, 200, { quiet: true }).then(
      (l) => alive && setList(l),
      () => {
        // An older engine, or a transfer that has gone: no list.
      },
    );
    return () => {
      alive = false;
    };
  }, [wanted, t.id]);
  if (!wanted || !list || list.files.length === 0) return null;
  return (
    <details className="text-xs" open={t.state === "running"} data-testid="transfer-files">
      <summary className="cursor-pointer text-[var(--color-muted)]">
        {tr("files_progress", { done: t.filesDone, total: t.filesTotal })}
      </summary>
      <ul className="mt-1 max-h-48 overflow-y-auto rounded-[var(--radius-field)] border border-[var(--color-border)] p-2 font-mono">
        {list.files.map((f) => (
          <li key={f.path} className="flex justify-between gap-3" dir="ltr">
            <span className="truncate" title={f.path}>
              {f.path}
            </span>
            <span className="shrink-0 text-[var(--color-muted)]">{formatBytes(f.size)}</span>
          </li>
        ))}
        {list.more && <li className="text-[var(--color-muted)]">{tr("transfer_files_more")}</li>}
      </ul>
    </details>
  );
}

/** Data that was damaged between this computer and the PS4, and sent again: how much, and what to
 *  check. Not once it failed: then the reason says it. */
export function DamagedLine({ t }: { t: Transfer }) {
  const tr = useTr();
  if (t.state === "failed" || (!t.damagedBlocks && !t.filesRestarted)) return null;
  return (
    <p role="status" className="text-xs text-[var(--color-warn)]" data-testid="damaged-line">
      {t.filesRestarted
        ? tr("upload_damaged_file")
        : tr("upload_damaged_blocks", { size: formatBytes((t.damagedBlocks ?? 0) * 1024 * 1024) })}
    </p>
  );
}

/** The same upload (from this computer, into the same folder) to every other saved PS4. Each is
 *  an upload of its own, followed in this list. */
/** How many changed files are named; the rest are only counted. */
const CHANGED_NAMES = 3;

/** A finished upload some of whose files were written to while they were being sent: which, and
 *  the way to send it again. Not for an archive (its password and what was left out are not known
 *  here) nor for a save, which is only put back from Saves. */
export function ChangedFiles({ t }: { t: Transfer }) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ tone: "good" | "bad"; text: string } | null>(null);
  const count = t.changedCount ?? 0;
  if (t.state !== "done" || count === 0) return null;
  const names = (t.changedFiles ?? []).slice(0, CHANGED_NAMES);
  const again = async () => {
    setBusy(true);
    setSaid(null);
    logAction(`send ${t.id} again: ${count} file(s) changed while it was sent`);
    try {
      const id = await createTransfer(t.addr, t.src, t.dest);
      const { start } = useActivity.getState();
      followTransfers(start("upload", localBaseName(t.src), { addr: t.addr, detail: t.dest, transfers: [id] }), [id]);
      setSaid({ tone: "good", text: tr("upload_added", { count: 1 }) });
    } catch (e) {
      setSaid({ tone: "bad", text: errorText(tr, e) });
    }
    setBusy(false);
  };
  return (
    <div className="flex flex-col items-start gap-2" data-testid="changed-files">
      <p className="text-sm break-words text-[var(--color-warn)]">
        {tr("transfer_changed_files", { count, files: names.join(", ") + (count > names.length ? ` +${count - names.length}` : "") })}
      </p>
      {!t.archive && !t.fromAddr && !t.dest.includes("/savedata") && (
        <Button variant="ghost" size="sm" onClick={() => void again()} disabled={busy || said?.tone === "good"} data-testid="changed-files-again">
          {tr("transfer_send_again")}
        </Button>
      )}
      {said && (
        <p role="status" className={said.tone === "bad" ? "text-xs text-[var(--color-bad)]" : "text-xs text-[var(--color-muted)]"}>
          {said.text}
        </p>
      )}
    </div>
  );
}

export function MirrorButton({ t }: { t: Transfer }) {
  const tr = useTr();
  const consoles = useConsolesStore((s) => s.consoles);
  const others = consoles.filter((c) => c.addr !== t.addr);
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ tone: "good" | "bad"; text: string } | null>(null);
  if (others.length === 0 || t.fromAddr || t.state === "cancelled" || t.state === "failed") return null;
  const mirror = async () => {
    setBusy(true);
    setSaid(null);
    logAction(`mirror ${t.id} to ${others.length} PS4(s)`);
    let added = 0;
    let firstError: unknown = null;
    const { start, finish } = useActivity.getState();
    for (const c of others) {
      const name = localBaseName(t.src);
      try {
        const id = t.archive ? await createArchiveTransfer(c.addr, t.src, t.dest) : await createTransfer(c.addr, t.src, t.dest);
        followTransfers(start(t.archive ? "extract" : "upload", name, { addr: c.addr, detail: t.dest, transfers: [id] }), [id]);
        added++;
      } catch (e) {
        finish(start("upload", name, { addr: c.addr, detail: t.dest }), "failed", { error: errorWords(e) });
        firstError ??= e;
      }
    }
    setBusy(false);
    setSaid(
      firstError
        ? { tone: "bad", text: `${tr("upload_add_failed", { count: others.length - added })} ${errorText(tr, firstError)}` }
        : { tone: "good", text: tr("upload_added", { count: added }) },
    );
  };
  return (
    <div className="flex flex-wrap items-center gap-2 rounded-[var(--radius-field)] border border-dashed border-[var(--color-border)] px-3 py-1.5 text-xs" data-testid="mirror-send">
      <span className="min-w-0 flex-1 text-[var(--color-muted)]">{tr("upload_mirror_label_v2", { count: others.length })}</span>
      <button
        type="button"
        onClick={() => void mirror()}
        disabled={busy}
        className="chip min-h-8 px-3 text-xs disabled:opacity-50"
        data-testid="mirror-send-button"
      >
        {busy ? tr("upload_mirror_busy") : tr("upload_mirror_send")}
      </button>
      {said && (
        <span role="status" className={said.tone === "bad" ? "w-full text-[var(--color-bad)]" : "w-full text-[var(--color-muted)]"}>
          {said.text}
        </span>
      )}
    </div>
  );
}
