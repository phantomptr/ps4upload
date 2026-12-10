import type { ReactNode } from "react";
import { useConfirm } from "../components/ConfirmDialog";
import { appIdle } from "../state/update";
import { useTr } from "../state/lang";

/** Installing an update closes the app, and the engine with it: an upload, an install streamed from
 *  here, Remote Play and a Play Room's friends all end. Asked first while any of them runs. */
export function useUpdateGuard(): { confirmInstall: () => Promise<boolean>; guardDialog: ReactNode } {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const confirmInstall = async () => {
    if (await appIdle()) return true;
    return confirm({
      title: tr("update_apk_busy_title"),
      body: tr("update_apk_busy"),
      confirmLabel: tr("update_apk_busy_confirm"),
      danger: true,
    });
  };
  return { confirmInstall, guardDialog: dialog };
}
