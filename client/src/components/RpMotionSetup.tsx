// Remote Play's motion controls: the controller's gyro and accelerometer go to the PS4 (a
// DualShock 4 this browser reads with WebHID, or a phone's own sensors). Not tried on a PS4 yet.

import { useEffect, useState } from "react";
import { Button } from "./Button";
import { Toggle } from "./Toggle";
import {
  askPhoneMotion,
  connectMotionController,
  motionControllerConnected,
  phoneMotionAvailable,
  reopenMotionControllers,
  webHidMotionAvailable,
} from "../lib/rpMotion";
import { useTr } from "../state/lang";

export function RpMotionSetup({ on: motion, onChange }: { on: boolean; onChange: (on: boolean) => void }) {
  const tr = useTr();
  const hid = webHidMotionAvailable();
  const phone = phoneMotionAvailable();
  const [connected, setConnected] = useState(motionControllerConnected);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (motion && hid) void reopenMotionControllers().then(setConnected);
  }, [motion, hid]);
  const toggle = (on: boolean) => {
    if (!on) return onChange(false);
    // A phone asks the person first (iOS); a computer's browser asks when the controller is picked.
    if (phone) void askPhoneMotion().then((ok) => ok && onChange(true));
    else onChange(true);
  };
  const pick = async () => {
    const ok = await connectMotionController();
    setConnected(ok || motionControllerConnected());
    setFailed(!ok);
  };
  return (
    <div className="flex flex-col gap-2" data-testid="rp-motion">
      <Toggle
        checked={motion}
        onChange={toggle}
        label={tr("rp_motion")}
        hint={tr("rp_motion_hint")}
        disabled={!hid && !phone}
        testId="rp-motion-toggle"
      />
      {!hid && !phone && <p className="text-xs text-[var(--color-muted)]">{tr("rp_motion_unavailable")}</p>}
      {motion && hid && (
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="secondary" size="sm" onClick={() => void pick()} data-testid="rp-motion-pick">
            {tr("rp_motion_pick")}
          </Button>
          <span className="text-xs text-[var(--color-muted)]" aria-live="polite">
            {connected ? tr("rp_motion_reading") : failed ? tr("rp_motion_failed") : tr("rp_motion_pick_hint")}
          </span>
        </div>
      )}
    </div>
  );
}
