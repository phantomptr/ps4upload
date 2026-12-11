/**
 * Volumes (/volumes): the PS4's drives: internal storage, extended storage and USB drives, with
 * free space, the file system each uses and whether it can be written to, a name for a drive that
 * can be told apart, and Eject on a USB drive (after asking).
 */
import { useState, type FormEvent } from "react";
import { HardDrive, Pencil, RefreshCw } from "lucide-react";
import type { Volume } from "../api/engine";
import { Button } from "../components";
import { Card, PageHeader } from "../components/Card";
import { driveLabel } from "../components/DriveSpace";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { Dialog } from "../components/Dialog";
import { KeptByApp } from "../components/KeptByApp";
import { StorageCard } from "../components/StorageCard";
import { logAction } from "../lib/appLog";
import { canName, DRIVE_NAME_MAX, needsMarker, setDriveName } from "../lib/driveNames";
import { driveRows } from "../lib/drives";
import { errorText } from "../lib/errorText";
import { helperState, useConsoleStatus } from "../lib/useConsoleStatus";
import { useEngineVersion } from "../lib/useEngineVersion";
import type { SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

export default function Volumes() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("volumes")} icon={HardDrive} description={tr("volumes_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <VolumesView key={ps4.addr} ps4={ps4} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function VolumesView({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const engine = useEngineVersion(15000);
  const { status, volumes, refresh } = useConsoleStatus(ps4.addr);
  const helper = helperState(status, engine.state === "up" ? engine.version : undefined);
  const reads = helper.up && !helper.needsPairing;
  const rows = volumes ? driveRows(volumes) : [];
  const [naming, setNaming] = useState<Volume | null>(null);
  const byPath = new Map((volumes ?? []).map((v) => [v.path, v]));
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <StorageCard addr={ps4.addr} reads={reads} volumes={volumes} refresh={refresh} />
      {reads && rows.length > 0 && (
        <Card
          title={tr("volumes_details")}
          actions={
            <Button variant="ghost" onClick={() => void refresh()}>
              <RefreshCw className="h-4 w-4" aria-hidden />
              {tr("check_again")}
            </Button>
          }
        >
          <ul className="flex flex-col divide-y divide-[var(--color-border)]" data-testid="volumes-details">
            {rows.map((r) => {
              const v = byPath.get(r.path);
              return (
                <li key={r.path} className="flex flex-wrap items-center gap-x-3 gap-y-1 py-2 text-sm">
                  <span className="font-medium">{driveLabel(tr, r)}</span>
                  <span className="font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                    {r.path}
                  </span>
                  {v?.fs && (
                    <span className="font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                      {v.fs}
                    </span>
                  )}
                  <span className="ms-auto text-xs text-[var(--color-muted)]">
                    {v?.writable === false ? tr("volumes_read_only") : tr("volumes_mounted_rw")}
                  </span>
                  {v && r.kind !== "internal" && canName(v) && (
                    <Button
                      variant="ghost"
                      className="min-h-7 px-2 py-0.5 text-xs"
                      onClick={() => setNaming(v)}
                      aria-label={`${tr("drive_name_edit")}: ${driveLabel(tr, r)}`}
                    >
                      <Pencil className="h-3.5 w-3.5" aria-hidden />
                      {tr("drive_name_edit")}
                    </Button>
                  )}
                </li>
              );
            })}
          </ul>
        </Card>
      )}
      {reads && <KeptByApp addr={ps4.addr} onChanged={() => void refresh()} />}
      {naming && (
        <NameDrive
          addr={ps4.addr}
          volume={naming}
          onClose={() => setNaming(null)}
          onNamed={() => {
            setNaming(null);
            void refresh();
          }}
        />
      )}
    </div>
  );
}

/** Give a drive a name, or take it away. */
function NameDrive({
  addr,
  volume,
  onClose,
  onNamed,
}: {
  addr: string;
  volume: Volume;
  onClose: () => void;
  onNamed: () => void;
}) {
  const tr = useTr();
  const [name, setName] = useState(volume.driveName ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError(null);
    logAction(`volumes: name ${volume.path}`);
    try {
      await setDriveName(addr, volume, name);
      onNamed();
    } catch (err) {
      setError(errorText(tr, err));
      setBusy(false);
    }
  };
  return (
    <Dialog title={tr("drive_name_edit")} onClose={onClose}>
      <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-3 text-sm">
        <p className="font-mono text-xs text-[var(--color-muted)]" dir="ltr">
          {volume.path}
        </p>
        <label className="flex flex-col gap-1">
          <span className="text-[var(--color-muted)]">{tr("name")}</span>
          <input
            className="min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3"
            value={name}
            onChange={(e) => setName(e.target.value)}
            maxLength={DRIVE_NAME_MAX}
            autoComplete="off"
            spellCheck={false}
            dir="auto"
          />
        </label>
        <p className="text-xs text-[var(--color-muted)]">{tr("drive_name_hint")}</p>
        {needsMarker(volume) && <p className="text-xs text-[var(--color-muted)]">{tr("drive_name_marker")}</p>}
        {error && (
          <p role="alert" className="error-text text-[var(--color-bad)]">
            {error}
          </p>
        )}
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>{tr("cancel")}</Button>
          <Button type="submit" variant="primary" disabled={busy}>
            {tr("console_rename_save")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
