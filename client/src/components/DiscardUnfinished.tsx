/** A copy to another PS4 that was cancelled or failed: removes the part that landed there. */
import { useState } from "react";
import { Trash2 } from "lucide-react";
import { discardUnfinished, type Transfer } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";

export function DiscardUnfinished({ transfer: t }: { transfer: Transfer }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [busy, setBusy] = useState(false);
  const [said, setSaid] = useState<{ ok: boolean; text: string } | null>(null);
  if ((t.state !== "cancelled" && t.state !== "failed") || t.bytesDone === 0 || !t.jobId) return null;
  const jobId = t.jobId;
  const go = async () => {
    const yes = await confirm({
      title: tr("copyto_discard"),
      body: tr("copyto_discard_body"),
      danger: true,
      confirmLabel: tr("delete"),
    });
    if (!yes) return;
    setBusy(true);
    setSaid(null);
    logAction(`copy: remove the unfinished part of ${t.id}`);
    try {
      await discardUnfinished(t.addr, jobId);
      setSaid({ ok: true, text: tr("copyto_discarded") });
    } catch (e) {
      setSaid({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex flex-wrap items-center gap-2">
      {!said?.ok && (
        <Button
          size="sm"
          variant="ghost"
          loading={busy}
          disabled={busy}
          leftIcon={<Trash2 className="h-3.5 w-3.5" aria-hidden />}
          onClick={() => void go()}
        >
          {tr("copyto_discard")}
        </Button>
      )}
      {said && (
        <p role={said.ok ? "status" : "alert"} className={`error-text text-xs ${said.ok ? "text-[var(--color-muted)]" : "text-[var(--color-bad)]"}`}>
          {said.text}
        </p>
      )}
      {dialog}
    </div>
  );
}
