import { useEffect } from "react";
import { setHelperSendAsker, useLoaderHelp } from "../state/helperSend";
import { useTr } from "../state/lang";
import { pushNotice } from "../state/toasts";
import { useAlert, useConfirm } from "./ConfirmDialog";
import { Dialog } from "./Dialog";
import { LoaderClosedCard } from "./LoaderClosedCard";

/** The questions a helper send asks, and how to start the ELF loader when a send found none
 *  (state/helperSend). Mounted once, in the shell. */
export function HelperSendDialogs() {
  const tr = useTr();
  const { confirm, dialog: question } = useConfirm();
  const { alert, dialog: message } = useAlert();
  const { ps4, close } = useLoaderHelp();
  useEffect(() => setHelperSendAsker({ confirm, alert }), [confirm, alert]);
  return (
    <>
      {ps4 && (
        <Dialog title={tr("send_helper")} onClose={close}>
          <LoaderClosedCard
            addr={ps4.addr}
            name={ps4.name}
            onHelp={close}
            onSent={() => {
              close();
              pushNotice("success", tr("helper_sent"));
            }}
          />
        </Dialog>
      )}
      {question}
      {message}
    </>
  );
}
