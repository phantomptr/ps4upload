/** Where the game is stored on this PS4: the drive and path of its package, its update and its
 *  add-ons, to copy or open in Files. */
import { useEffect, useState } from "react";
import { Copy, FolderOpen, HardDrive } from "lucide-react";
import { useNavigate } from "react-router";
import { getVolumes, listDir } from "../../api/engine";
import { Button } from "../../components";
import { writeClipboard } from "../../lib/clipboard";
import { driveRows, type DriveRow } from "../../lib/drives";
import { useTr } from "../../state/lang";
import { pushNotice } from "../../state/toasts";
import { drivesToAsk, driveWords, findPlaces, type StoredPlace } from "./whereStored";

export interface StoredRead {
  /** The PS4 answered, or could not: nothing more is coming. */
  done: boolean;
  places: StoredPlace[];
  drives: DriveRow[] | null;
}

const NOT_READ: StoredRead = { done: false, places: [], drives: null };

/** Looks for the installed game's places; again when `stamp` changes. */
export function useStoredPlaces(
  addr: string,
  titleId: string,
  { extended, addOns, stamp }: { extended: boolean; addOns: boolean; stamp: string },
): StoredRead {
  const key = `${addr}|${titleId}|${extended}|${addOns}|${stamp}`;
  const [read, setRead] = useState<StoredRead & { key: string }>({ ...NOT_READ, key: "" });
  useEffect(() => {
    if (!stamp) return;
    let gone = false;
    void (async () => {
      const drives = await getVolumes(addr, { quiet: true }).then(driveRows, () => null);
      const list = async (dir: string) => (await listDir(addr, dir, 0, 100, { quiet: true })).entries;
      const places = gone ? [] : await findPlaces(list, titleId, drivesToAsk(drives, extended), addOns);
      if (!gone) setRead({ key, done: true, places, drives });
    })();
    return () => {
      gone = true;
    };
  }, [key, addr, titleId, extended, addOns, stamp]);
  return read.key === key ? read : NOT_READ;
}

const WHAT: Record<StoredPlace["what"], string> = {
  game: "install_kind_game",
  update: "install_kind_update",
  addon: "collection_addons_title",
};

export function GameLocations({ done, places, drives }: StoredRead) {
  const tr = useTr();
  const navigate = useNavigate();
  if (!done) return null;

  const copy = async (path: string) => {
    if (await writeClipboard(path)) pushNotice("info", tr("collection.path_copied"));
    else pushNotice("warn", path);
  };
  return (
    <section className="mb-4" aria-label={tr("files_location")} data-testid="game-locations">
      <h3 className="mb-1 text-xs font-medium text-[var(--color-muted)]">{tr("files_location")}</h3>
      <ul className="divide-y divide-[var(--color-border)]">
        {places.map((p) => (
          <li key={p.path} className="flex items-start gap-2 py-2">
            <HardDrive size={15} className="mt-0.5 shrink-0 text-[var(--color-muted)]" aria-hidden />
            <div className="min-w-0 flex-1">
              <p className="text-sm">
                <span className="font-medium" dir="auto">
                  {driveWords(tr, p.path, drives)}
                </span>{" "}
                <span className="inline-block text-[var(--color-muted)]">· {tr(WHAT[p.what])}</span>
              </p>
              <p className="mt-0.5 font-mono text-xs break-all text-[var(--color-muted)] select-text">
                <bdi dir="ltr">{p.path}</bdi>
              </p>
            </div>
            <div className="flex shrink-0 items-center">
              <Button
                size="sm"
                variant="ghost"
                aria-label={`${tr("collection.copy_path")}: ${p.path}`}
                title={tr("collection.copy_path")}
                leftIcon={<Copy size={13} aria-hidden />}
                onClick={() => void copy(p.path)}
              />
              <Button
                size="sm"
                variant="ghost"
                aria-label={`${tr("game_show_in_files")}: ${p.path}`}
                title={tr("game_show_in_files")}
                leftIcon={<FolderOpen size={13} aria-hidden />}
                onClick={() => void navigate(`/files?path=${encodeURIComponent(p.folder)}`)}
              />
            </div>
          </li>
        ))}
      </ul>
      {!places.some((p) => p.what === "game") && <p className="py-1 text-xs text-[var(--color-muted)]">{tr("game_location_unknown")}</p>}
    </section>
  );
}
