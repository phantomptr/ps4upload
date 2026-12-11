/**
 * The PS4's drives, under the grid: package files lying there (a USB drive's top folder, /data/pkg)
 * that are not installed games. One line says how many there are and opens them, each with Install;
 * Files has the rest.
 */
import { useEffect, useState } from "react";
import { Link, useNavigate } from "react-router";
import { FileArchive, FolderOpen, PackagePlus } from "lucide-react";
import { getVolumes, listDir } from "../../api/engine";
import { Button, Dialog } from "../../components";
import { logAction } from "../../lib/appLog";
import { formatBytes } from "../../lib/format";
import { packageFolders } from "../../lib/ps4Packages";
import { join } from "../../lib/ps4Path";
import { isInstalling } from "../../lib/install";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useInstallQueue } from "../../state/installQueue";
import { useTr } from "../../state/lang";

interface Found {
  path: string;
  name: string;
  size: number;
}

/** The packages in the folders looked at; one that does not answer is left out. */
async function find(addr: string): Promise<Found[]> {
  const volumes = await getVolumes(addr, { quiet: true }).catch(() => []);
  const out: Found[] = [];
  for (const dir of packageFolders(volumes.map((v) => v.path))) {
    const page = await listDir(addr, dir, 0, 200, { quiet: true }).catch(() => null);
    for (const e of page?.entries ?? [])
      if (e.kind === "file" && e.name.toLowerCase().endsWith(".pkg")) out.push({ path: join(dir, e.name), name: e.name, size: e.size });
  }
  return out;
}

export function Ps4Packages({ addr }: { addr: string }) {
  const tr = useTr();
  const navigate = useNavigate();
  const up = useConsoleRuntime(addr).light === "up";
  const [found, setFound] = useState<Found[]>([]);
  const [open, setOpen] = useState(false);
  const add = useInstallQueue((s) => s.add);
  const items = useInstallQueue((s) => s.items);
  useEffect(() => {
    if (!up) return;
    let gone = false;
    void find(addr).then((f) => !gone && setFound(f));
    return () => {
      gone = true;
    };
  }, [addr, up]);
  if (!up || found.length === 0) return null;

  return (
    <>
      <div className="surface-panel flex flex-wrap items-center gap-3 !rounded-[var(--radius-card)] px-5 py-3 text-sm" data-testid="games-ps4-packages">
        <FileArchive size={15} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
        <span className="min-w-0 flex-1 basis-[12rem]">{tr("games_ps4_packages_line", { n: found.length })}</span>
        <Button size="sm" onClick={() => setOpen(true)}>
          {tr("games_unlinked_show")}
        </Button>
      </div>
      {open && (
        <Dialog wide title={tr("games_ps4_packages_line", { n: found.length })} onClose={() => setOpen(false)}>
          <ul className="flex flex-col gap-2">
            {found.map((f) => (
              <li key={f.path} className="flex flex-wrap items-center gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2 text-sm">
                <span className="min-w-0 flex-1 basis-[12rem]">
                  <span className="block truncate" dir="auto" title={f.name}>
                    {f.name}
                  </span>
                  <span className="block truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                    {formatBytes(f.size)} · {f.path}
                  </span>
                </span>
                <Button
                  size="sm"
                  variant="ghost"
                  leftIcon={<FolderOpen size={13} aria-hidden />}
                  onClick={() => void navigate(`/files?path=${encodeURIComponent(f.path.slice(0, f.path.lastIndexOf("/")))}`)}
                  aria-label={`${tr("game_show_in_files")}: ${f.name}`}
                  title={tr("game_show_in_files")}
                />
                {isInstalling(items, addr, f.path) ? (
                  <Link to="/send" className="text-xs font-medium text-[var(--color-accent-bright)] hover:underline">
                    {tr("library_in_list")}
                  </Link>
                ) : (
                  <Button
                    size="sm"
                    variant="primary"
                    leftIcon={<PackagePlus size={13} aria-hidden />}
                    onClick={() => {
                      logAction("games: install a package from the PS4's drive");
                      add(addr, "console", [f.path]);
                    }}
                    aria-label={tr("library_install_name", { name: f.name })}
                  >
                    {tr("library_install")}
                  </Button>
                )}
              </li>
            ))}
          </ul>
        </Dialog>
      )}
    </>
  );
}
