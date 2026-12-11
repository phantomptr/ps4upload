import { useState } from "react";
import { Power } from "lucide-react";
import { stopHelper } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { busyOn, stopHelperFlow } from "../lib/stopHelper";
import { useActivity } from "../state/activity";
import { helperStoppedByHand } from "../state/bringUp";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";

/** "Stop helper" on a saved PS4: asks, refuses while the app works on that PS4, then turns the
 *  helper off (it stays off until it is sent again). */
export function StopHelperButton({ addr, onStopped }: { addr: string; onStopped: () => void }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [working, setWorking] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  const onClick = async () => {
    setMessage(null);
    try {
      const out = await stopHelperFlow(addr, {
        confirm: async () => {
          const ok = await confirm({
            title: tr("helper_stop_confirm_title"),
            body: tr("helper_stop_confirm_body"),
            danger: true,
            confirmLabel: tr("helper_stop_button"),
          });
          // "Stopping…" once the person said yes, not while the question is open.
          if (ok) setWorking(true);
          return ok;
        },
        busy: (a) => busyOn(useActivity.getState().entries, a),
        stop: (a) => stopHelper(a),
      });
      if (out.kind === "busy") setMessage(tr("helper_stop_busy"));
      else if (out.kind === "failed") setMessage(tr("helper_stop_failed", { error: errorText(tr, out.error) }));
      else if (out.kind === "stopped") {
        logAction("stop helper");
        // Not sent again by itself.
        helperStoppedByHand(addr);
        onStopped();
      }
    } finally {
      setWorking(false);
    }
  };

  return (
    <div className="flex flex-col gap-2">
      {dialog}
      <div>
        <Button size="sm" leftIcon={<Power className="h-4 w-4" aria-hidden />} loading={working} onClick={() => void onClick()}>
          {working ? tr("helper_stopping") : tr("helper_stop_button")}
        </Button>
      </div>
      {message && (
        <p role="alert" className="error-text text-sm text-[var(--color-warn)]">
          {message}
        </p>
      )}
    </div>
  );
}
