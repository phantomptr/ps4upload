/** Upload & Install: why nothing on the list starts, when that is the PS4 (its helper does not
 *  answer), and the press that helps. The list itself goes on by itself. */
import { hostOf } from "../lib/addr";
import { useInstallQueue } from "../state/installQueue";
import { useTr } from "../state/lang";
import { Callout } from "./Callout";
import { ConsoleNextStep } from "./ConsoleNextStep";

export function QueueWaits({ addr, name }: { addr: string; name?: string }) {
  const tr = useTr();
  const host = hostOf(addr).toLowerCase();
  const waits = useInstallQueue((s) => s.queueConsoles.some((c) => c.console === host && c.waitingFor === "console"));
  if (!waits) return null;
  return (
    <div data-testid="queue-waits">
      <Callout tone="warn" title={tr("queue_waiting_console")} action={<ConsoleNextStep addr={addr} name={name} how="upload & install" />}>
        {tr("queue_waits_console")}
      </Callout>
    </div>
  );
}
