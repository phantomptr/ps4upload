// Folder sizes for Files: the known sizes of the folders in the open folder, reloaded while this
// PS4 has folders being measured, and the Measure sizes action. Not tried on a PS4 yet.

import { useCallback, useEffect, useRef, useState } from "react";
import {
  cancelFolderSizes,
  getFolderSizes,
  measureFolderSizes,
  measuringFor,
  type FolderSize,
  type FolderSizes,
} from "../api/folderSizes";

/** While folders are measured, the sizes are read this often. */
const POLL_MS = 2500;

export function useFolderSizes(addr: string, dir: string) {
  const [sizes, setSizes] = useState<FolderSizes | null>(null);
  const [error, setError] = useState<unknown>(null);
  const live = useRef(true);

  const load = useCallback(async () => {
    try {
      const s = await getFolderSizes(addr, dir, { quiet: true });
      if (live.current) setSizes(s);
    } catch {
      // An engine from before folder sizes: the column says "Folder" as before.
    }
  }, [addr, dir]);

  useEffect(() => {
    live.current = true;
    setSizes(null);
    void load();
    return () => {
      live.current = false;
    };
  }, [load]);

  const measuring = !!sizes && measuringFor(sizes.queue, addr);
  useEffect(() => {
    if (!measuring) return;
    const t = setInterval(() => void load(), POLL_MS);
    return () => clearInterval(t);
  }, [measuring, load]);

  const measure = useCallback(async () => {
    setError(null);
    try {
      await measureFolderSizes(addr, { dir });
      await load();
    } catch (e) {
      setError(e);
    }
  }, [addr, dir, load]);

  const cancel = useCallback(async () => {
    try {
      await cancelFolderSizes(addr);
    } finally {
      await load();
    }
  }, [addr, load]);

  const of = useCallback((name: string): FolderSize | null => sizes?.children[name] ?? null, [sizes]);

  return { sizes, measuring, measure, cancel, of, error };
}
