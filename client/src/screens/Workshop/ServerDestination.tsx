// Save to: a server. One of the saved servers (Shared Folders) and the folder on it a game folder
// is written to, straight, one file at a time.

import { useEffect, useId, useState } from "react";

import { listSources, type Source } from "../../api/engine";
import { takesFiles } from "../../lib/cloudDrives";
import { useTr } from "../../state/lang";

const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

/** Where a game folder goes on a server: the saved server's id and a folder on it. */
export interface ServerFolder {
  sourceId: string;
  dir: string;
}

/** The servers a folder can be written to (an NFS share or a cloud drive is read here, never written). */
export function writableServers(sources: readonly Source[]): Source[] {
  return sources.filter(takesFiles);
}

/** "NAS › /games/CUSA12345-app": where the folder goes, for a sentence. */
export function serverPathText(name: string, dir: string, folder: string): string {
  const d = dir.trim().replace(/\/+$/, "");
  return `${name} › ${d ? (d.startsWith("/") ? d : `/${d}`) : ""}/${folder}`;
}

export function ServerDestination({
  value,
  onChange,
  folderName,
}: {
  value: ServerFolder;
  onChange: (v: ServerFolder) => void;
  /** The game folder's name, to show where it goes. */
  folderName?: string;
}) {
  const tr = useTr();
  const serverId = useId();
  const dirId = useId();
  const [sources, setSources] = useState<Source[] | null>(null);
  useEffect(() => {
    listSources({ quiet: true })
      .then(setSources)
      .catch(() => setSources([]));
  }, []);
  const servers = writableServers(sources ?? []);
  const known = servers.find((s) => s.id === value.sourceId);

  if (sources !== null && servers.length === 0) {
    return (
      <p className="text-xs text-[var(--color-warn)]" data-testid="server-dest-none">
        {tr("auto_backup_server_none")}
      </p>
    );
  }
  return (
    <div className="flex flex-col gap-2 text-sm" data-testid="server-dest">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <label htmlFor={serverId} className="text-[var(--color-muted)]">
          {tr("saves_server_server", undefined, "Server")}
        </label>
        <select
          id={serverId}
          className={fieldClass}
          data-testid="server-dest-server"
          value={known ? value.sourceId : ""}
          onChange={(e) => onChange({ sourceId: e.target.value, dir: value.dir })}
        >
          <option value="" disabled>
            {tr("fpkg.save_to_server_choose", undefined, "Choose a server")}
          </option>
          {servers.map((s) => (
            <option key={s.id} value={s.id}>
              {s.name}
            </option>
          ))}
        </select>
        <label htmlFor={dirId} className="text-[var(--color-muted)]">
          {tr("fpkg.save_to_server_pick", undefined, "Folder on the server to save it in")}
        </label>
        <input
          id={dirId}
          className={`${fieldClass} min-w-0 flex-1`}
          value={value.dir}
          onChange={(e) => onChange({ sourceId: value.sourceId, dir: e.target.value })}
          placeholder="/games"
          data-testid="server-dest-dir"
          dir="ltr"
          spellCheck={false}
          autoComplete="off"
        />
      </div>
      <span className="break-all text-xs text-[var(--color-muted)]" data-testid="server-dest-path" dir="auto">
        {known
          ? tr(
              "image_dest_goes_to",
              { path: serverPathText(known.name, value.dir, folderName || "…") },
              "Goes to {path}",
            )
          : tr("fpkg.save_to_server_no_folder", undefined, "Choose a server and a folder on it.")}
      </span>
    </div>
  );
}
