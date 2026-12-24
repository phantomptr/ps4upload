/** After an install from a package on the PS4's own storage: the copy is still there and takes its
 *  room twice. Deleted only when pressed, after the question Already on the PS4 asks too. */
import { useState } from "react";
import { Trash2 } from "lucide-react";
import { deletePath, waitForDelete } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import type { InstallItem } from "../lib/install";
import { isCopy, readAutoRemove } from "../lib/onPs4Packages";
import { track } from "../state/activity";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";

/** Whether a finished install left a copy to offer to delete. (A package in parts stays: its parts
 *  are only read. With auto-delete on, it goes by itself.) */
export function leftCopy(item: Pick<InstallItem, "state" | "source" | "path" | "parts">): boolean {
  return item.state === "done" && item.source === "console" && isCopy(item.path) && item.parts < 2 && !readAutoRemove();
}

export function KeptCopy({ item }: { item: InstallItem }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [busy, setBusy] = useState(false);
  const [gone, setGone] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const remove = async () => {
    const yes = await confirm({
      title: tr("delete_name", { name: item.name }),
      body: tr("delete_file_confirm"),
      details: [item.path],
      danger: true,
      confirmLabel: tr("delete"),
    });
    if (!yes) return;
    setBusy(true);
    setError(null);
    logAction(`install: delete the copy ${item.path}`);
    try {
      await track("delete", item.name, { addr: item.addr, detail: item.path }, async () => waitForDelete(item.addr, await deletePath(item.addr, item.path), item.path));
      setGone(true);
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };
  if (gone) return null;
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-[var(--color-muted)]" data-testid="kept-copy">
      {dialog}
      <span>{tr("install_copy_kept", { size: formatBytes(item.size || item.length) })}</span>
      <Button size="sm" loading={busy} leftIcon={<Trash2 className="h-3.5 w-3.5" aria-hidden />} onClick={() => void remove()}>
        {tr("install_copy_delete")}
      </Button>
      {error && (
        <span role="alert" className="error-text text-[var(--color-bad)]">
          {error}
        </span>
      )}
    </div>
  );
}
