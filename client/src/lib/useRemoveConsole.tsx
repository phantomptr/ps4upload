import type { ReactNode } from "react";
import { useConfirm } from "../components/ConfirmDialog";
import { forgetConsole } from "../state/forgetConsole";
import { useTr } from "../state/lang";

/**
 * Taking a PS4 off the list from the shell: the one question and the one removal, for a console's
 * menu and for Manage PS4s. `askRemove` always asks first and answers whether it was removed. Render
 * `dialog` somewhere in the caller.
 */
export function useRemoveConsole(): {
  askRemove: (console: { addr: string; name: string }) => Promise<boolean>;
  dialog: ReactNode;
} {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const askRemove = async ({ addr, name }: { addr: string; name: string }) => {
    const ok = await confirm({
      title: tr("console_tab_remove_title", { name }),
      body: tr("console_tab_remove_body"),
      confirmLabel: tr("remove"),
      danger: true,
    });
    if (ok) forgetConsole(addr);
    return ok;
  };
  return { askRemove, dialog };
}
