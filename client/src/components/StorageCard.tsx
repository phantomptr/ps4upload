import { useState } from "react";
import { HardDrive } from "lucide-react";
import { ejectUsb, type Volume } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { errorWords, useActivity } from "../state/activity";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Card } from "./Card";
import { Dialog } from "./Dialog";
import { DriveSpace } from "./DriveSpace";

/** The PS4's drives with free space, and Eject on a USB drive after asking (Hardware, Drives). */
export function StorageCard({
  addr,
  reads,
  volumes,
  refresh,
  className,
}: {
  addr: string;
  /** Whether the helper answers (nothing to show otherwise). */
  reads: boolean;
  volumes: Volume[] | null | undefined;
  refresh: () => void | Promise<void>;
  className?: string;
}) {
  const tr = useTr();
  const [eject, setEject] = useState<{ path: string; label: string } | null>(null);
  const [ejectNote, setEjectNote] = useState<{ ok: boolean; text: string } | null>(null);
  const [ejecting, setEjecting] = useState(false);

  const doEject = async (path: string, label: string) => {
    setEjecting(true);
    logAction(`usb: eject ${path}`);
    const { start, finish } = useActivity.getState();
    const act = start("eject", label, { addr, detail: path });
    try {
      await ejectUsb(addr, path);
      finish(act, "done");
      setEjectNote({ ok: true, text: tr("usb_ejected", { name: label }) });
      void refresh();
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setEjectNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setEjecting(false);
      setEject(null);
    }
  };

  return (
    <Card title={tr("storage")} icon={HardDrive} className={className}>
      <p className="mb-3 text-xs text-[var(--color-muted)]">{tr("hw_storage_about")}</p>
      {reads && volumes ? (
        <DriveSpace volumes={volumes} onEject={(path, label) => setEject({ path, label })} />
      ) : (
        <p className="text-sm text-[var(--color-muted)]">{tr("home_needs_helper")}</p>
      )}
      {ejectNote && (
        <p
          role={ejectNote.ok ? "status" : "alert"}
          className={`error-text mt-3 text-sm ${ejectNote.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}
        >
          {ejectNote.text}
        </p>
      )}
      {eject && (
        <Dialog title={tr("usb_eject_title", { name: eject.label })} onClose={() => setEject(null)}>
          <p className="text-sm">{tr("usb_eject_confirm")}</p>
          <div className="mt-4 flex justify-end gap-2">
            <Button onClick={() => setEject(null)}>{tr("cancel")}</Button>
            <Button variant="primary" disabled={ejecting} onClick={() => void doEject(eject.path, eject.label)}>
              {tr("usb_eject")}
            </Button>
          </div>
        </Dialog>
      )}
    </Card>
  );
}
