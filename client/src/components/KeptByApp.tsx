import { useEffect, useState } from "react";
import { Link } from "react-router";
import { Archive, Eraser, FolderOpen, Trash2 } from "lucide-react";
import { deletePath, waitForJob } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { filesViewLink } from "../lib/filesViews";
import { formatBytes } from "../lib/format";
import { keptByApp, type KeptRow } from "../lib/keptByApp";
import { track } from "../state/activity";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";

const LINK = "inline-flex min-h-9 items-center gap-1.5 text-sm font-medium text-[var(--color-accent-bright)] hover:underline";

/** Volumes › Kept by PS4Upload: what the app itself keeps on the PS4 and how much it holds. Test
 *  files can be deleted from here; the snapshots are only opened. */
export function KeptByApp({ addr, onChanged }: { addr: string; onChanged: () => void }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [rows, setRows] = useState<KeptRow[]>([]);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [round, setRound] = useState(0);
  useEffect(() => {
    let gone = false;
    keptByApp(addr).then(
      (r) => !gone && setRows(r),
      () => !gone && setRows([]),
    );
    return () => {
      gone = true;
    };
  }, [addr, round]);

  const clean = async (row: KeptRow) => {
    const yes = await confirm({
      title: tr("kept_clean_title"),
      body: tr("kept_clean_body", { path: row.path, size: formatBytes(row.bytes) }),
      confirmLabel: tr("delete"),
      danger: true,
    });
    if (!yes) return;
    setBusy(row.path);
    setError("");
    logAction(`volumes: delete ${row.path}`);
    try {
      await track("delete", row.path, { addr, totalBytes: row.bytes }, async () => {
        const job = await waitForJob(addr, await deletePath(addr, row.path));
        if (job !== "gone" && job.state !== "done") throw new Error(job.error || job.state);
      });
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy("");
      setRound((n) => n + 1);
      onChanged();
    }
  };

  return (
    <Card
      title={tr("kept_title")}
      actions={
        <Link to="/cleanup" className={LINK}>
          <Eraser size={14} aria-hidden />
          {tr("volumes_free_up")}
        </Link>
      }
    >
      {dialog}
      {error && (
        <p role="alert" className="error-text mb-2 text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
      {rows.length === 0 ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("kept_nothing")}</p>
      ) : (
        <ul className="divide-y divide-[var(--color-border)]" data-testid="kept-by-app">
          {rows.map((r) => (
            <li key={r.path} className="flex flex-wrap items-center gap-2 py-2 text-sm">
              <div className="min-w-0 flex-1 basis-[12rem]">
                <p className="flex items-center gap-1.5 font-medium">
                  {r.kind === "snapshots" && <Archive size={14} aria-hidden />}
                  {tr(r.kind === "snapshots" ? "snap_list" : "kept_tests")}
                </p>
                <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                  {r.path}
                </p>
              </div>
              <span className="text-xs tabular-nums text-[var(--color-muted)]">{formatBytes(r.bytes)}</span>
              {r.kind === "snapshots" ? (
                <Link to={filesViewLink("snapshots")} className={LINK}>
                  <FolderOpen size={14} aria-hidden />
                  {tr("kept_open")}
                </Link>
              ) : (
                <Button size="sm" loading={busy === r.path} disabled={busy !== ""} leftIcon={<Trash2 size={14} aria-hidden />} onClick={() => void clean(r)}>
                  {tr("delete")}
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
    </Card>
  );
}
