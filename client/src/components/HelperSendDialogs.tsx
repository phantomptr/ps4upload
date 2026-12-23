import { useEffect } from "react";
import { setHelperSendAsker, useHelperSend, useLoaderHelp } from "../state/helperSend";
import { useTr } from "../state/lang";
import { pushNotice } from "../state/toasts";
import { useAlert, useConfirm } from "./ConfirmDialog";
import { Dialog } from "./Dialog";
import { HelperSendStatus } from "./HelperSendStatus";

/** The questions a helper send asks, and how to start the ELF loader when a send found none
 *  (state/helperSend). Mounted once, in the shell. */
export function HelperSendDialogs() {
  const { confirm, dialog: question } = useConfirm();
  const { alert, dialog: message } = useAlert();
  const { ps4 } = useLoaderHelp();
  useEffect(() => setHelperSendAsker({ confirm, alert }), [confirm, alert]);
  return (
    <>
      {ps4 && <LoaderHelp key={ps4.addr} addr={ps4.addr} name={ps4.name} />}
      {question}
      {message}
    </>
  );
}

function LoaderHelp({ addr, name }: { addr: string; name?: string }) {
  const tr = useTr();
  const close = useLoaderHelp((s) => s.close);
  const view = useHelperSend(addr);
  // Sent: the dialog goes, and the place it was pressed at says the rest.
  const sent = view?.kind === "busy" && view.step === "start";
  const over = sent || !view || view.kind === "up";
  useEffect(() => {
    if (!over) return;
    if (sent) pushNotice("success", tr("helper_sent"));
    close();
  }, [over, sent, close, tr]);
  return (
    <Dialog title={tr("send_helper")} onClose={close}>
      <HelperSendStatus addr={addr} name={name} loaderHelp onHelp={close} />
    </Dialog>
  );
}
