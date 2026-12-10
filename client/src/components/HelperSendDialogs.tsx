import { useEffect } from "react";
import { setHelperSendAsker } from "../state/helperSend";
import { useAlert, useConfirm } from "./ConfirmDialog";

/** The questions a helper send asks (state/helperSend). Mounted once, in the shell. */
export function HelperSendDialogs() {
  const { confirm, dialog: question } = useConfirm();
  const { alert, dialog: message } = useAlert();
  useEffect(() => setHelperSendAsker({ confirm, alert }), [confirm, alert]);
  return (
    <>
      {question}
      {message}
    </>
  );
}
