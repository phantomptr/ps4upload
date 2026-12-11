import { useState } from "react";

import { helperSendError } from "../lib/errorText";
import { sendHelperTo } from "../state/helperSend";
import { useTr } from "../state/lang";
import { pushNotice } from "../state/toasts";
import { Button } from "./Button";

/** Sends the helper to this PS4, from where its absence is what is in the way. */
export function SendHelperHere({ addr, name }: { addr: string; name?: string }) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  const send = async () => {
    setBusy(true);
    try {
      if (await sendHelperTo(addr, name, { how: "play" })) pushNotice("success", tr("helper_sent"));
    } catch (e) {
      pushNotice("critical", helperSendError(tr, e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Button size="sm" variant="primary" loading={busy} disabled={busy} onClick={() => void send()} data-testid="play-send-helper">
      {busy ? tr("sending_helper") : tr("send_helper")}
    </Button>
  );
}
