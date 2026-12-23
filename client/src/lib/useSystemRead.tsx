import type { ReactNode } from "react";

import { useConfirm } from "../components/ConfirmDialog";
import { useUploadSettings } from "../state/uploadSettings";
import { useTr } from "../state/lang";
import { needsSystemRead } from "./ps4Path";

/**
 * Files lists the PS4's own folders, so a download from them has to work. The helper reads them only
 * when told to (Settings › System files, off at first): asked once, at the download, and then
 * allowed for good. Reading only; nothing else opens up. `ok(path)`: whether to go on.
 */
export function useSystemRead(): { ok: (path: string) => Promise<boolean>; dialog: ReactNode } {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const ok = async (path: string) => {
    if (!needsSystemRead(path) || useUploadSettings.getState().systemFileRead) return true;
    const yes = await confirm({
      title: tr("fs_system_download_title", undefined, "Download one of the PS4's own files?"),
      message: tr(
        "fs_system_download_body",
        undefined,
        "This belongs to the PS4's system. Downloading a copy is safe: nothing on the PS4 changes. PS4Upload won't ask again.",
      ),
      confirmLabel: tr("fs_system_download_ok", undefined, "Download a copy"),
    });
    if (yes) useUploadSettings.getState().setSystemFileRead(true);
    return yes;
  };
  return { ok, dialog };
}
