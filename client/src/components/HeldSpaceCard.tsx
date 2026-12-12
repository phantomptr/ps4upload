import { useEffect, useRef, useState } from "react";
import { Loader2, SearchCheck } from "lucide-react";
import { cancelDiskUsage, diskUsageStatus, getVolumes, startDiskUsage } from "../api/engine";
import { driveRows, type DriveRow } from "../lib/drives";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { assessHeld, checkableDrives, heldLineKey, type HeldVerdict } from "../lib/heldSpace";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Callout } from "./Callout";
import { driveLabel } from "./DriveSpace";

interface Result {
  verdict: HeldVerdict;
  unaccounted: number;
  skipped: number;
}

const POLL_MS = 800;

/**
 * "Space no file uses": for each USB or extended storage drive, whether the drive counts more
 * space as used than its files take, which is what a deleted file something still holds looks
 * like. Run only when asked: it adds up every file on the drive (names and sizes only).
 */
export function HeldSpaceCard({ addr }: { addr: string }) {
  const tr = useTr();
  const [drives, setDrives] = useState<DriveRow[]>([]);
  const [running, setRunning] = useState<string | null>(null);
  const [results, setResults] = useState<Record<string, Result>>({});
  const [error, setError] = useState<string | null>(null);
  const walk = useRef<string | null>(null);

  useEffect(() => {
    let gone = false;
    getVolumes(addr, { quiet: true }).then(
      (v) => !gone && setDrives(checkableDrives(driveRows(v))),
      () => {
        // No list, no card: Storage says why when it is opened.
      },
    );
    return () => {
      gone = true;
    };
  }, [addr]);

  // A walk still going when the screen closes is stopped.
  useEffect(
    () => () => {
      if (walk.current) void cancelDiskUsage(walk.current, { quiet: true }).catch(() => undefined);
    },
    [],
  );

  if (drives.length === 0) return null;

  const usedOf = async (path: string): Promise<number> => {
    const v = (await getVolumes(addr, { quiet: true })).find((x) => x.path === path);
    if (!v || !(v.total > 0)) throw new Error(tr("cleanup_held_gone"));
    return Math.max(0, v.total - v.free);
  };

  const run = async (path: string) => {
    setRunning(path);
    setError(null);
    try {
      const usedBefore = await usedOf(path);
      let s = await startDiskUsage(addr, path);
      walk.current = s.id;
      while (s.state === "running") {
        await new Promise((r) => setTimeout(r, POLL_MS));
        if (walk.current !== s.id) return;
        s = await diskUsageStatus(s.id, { quiet: true });
      }
      walk.current = null;
      if (s.state !== "done") throw new Error(s.error || tr("cleanup_held_stopped"));
      const usedAfter = await usedOf(path);
      const r = assessHeld({
        usedBefore,
        usedAfter,
        filesBytes: s.bytes,
        files: s.files,
        dirs: s.tree?.dirs ?? s.dirsScanned,
        skipped: s.skipped,
        partial: !!s.partial,
      });
      setResults((prev) => ({ ...prev, [path]: { ...r, skipped: s.skipped } }));
    } catch (e) {
      walk.current = null;
      setError(tr("cleanup_held_failed", { error: errorText(tr, e) }));
    } finally {
      setRunning(null);
    }
  };

  const lines = drives.flatMap((d) => {
    const r = results[d.path];
    if (!r) return [];
    const text = tr(heldLineKey(r.verdict, r.skipped), {
      drive: driveLabel(tr, d),
      size: formatBytes(r.unaccounted),
      count: r.skipped,
    });
    return [{ key: d.path, text, found: r.verdict === "held" }];
  });
  const found = lines.some((l) => l.found);

  return (
    <Callout tone={found ? "warn" : "info"} title={tr("cleanup_held_title")}>
      <div className="flex flex-col gap-2" data-testid="cleanup-held">
        <p>{tr("cleanup_held_intro")}</p>
        <div className="flex flex-wrap items-center gap-2">
          {drives.map((d) => {
            const drive = driveLabel(tr, d);
            return (
              <Button
                key={d.path}
                size="sm"
                disabled={running !== null}
                onClick={() => void run(d.path)}
                data-testid={`cleanup-held-check-${d.path}`}
              >
                {running === d.path ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
                ) : (
                  <SearchCheck className="h-3.5 w-3.5" aria-hidden />
                )}
                {running === d.path ? tr("cleanup_held_checking", { drive }) : tr("cleanup_held_check", { drive })}
              </Button>
            );
          })}
        </div>
        {lines.map((l) => (
          <p key={l.key} role="status">
            {l.text}
          </p>
        ))}
        {found && <p className="text-xs">{tr("cleanup_held_found_help")}</p>}
        {error && (
          <p role="alert" className="text-[var(--color-bad)]">
            {error}
          </p>
        )}
      </div>
    </Callout>
  );
}
