/** The one press that brings a PS4 back from the state it is in: pair, send the helper, wake it, or
 *  look for it. Shown where a screen cannot go on without it, so nobody has to work out which
 *  screen has the button. Nothing for a PS4 that answers, or was not asked yet. */
import { useConsoleRuntime } from "../state/consoleStatus";
import { useTr } from "../state/lang";
import { ConsoleAway } from "./ConsoleAway";
import { PairButton } from "./PairingDialog";
import { SendHelperHere } from "./SendHelperHere";
import { WakeSignIn } from "./WakeSignIn";

export function ConsoleNextStep({ addr, name, how }: { addr: string; name?: string; how: string }) {
  const tr = useTr();
  const { light, status } = useConsoleRuntime(addr);
  switch (light) {
    case "pairing":
      return <PairButton addr={addr} />;
    case "idle":
      return status?.resting ? <WakeSignIn addr={addr} /> : <SendHelperHere addr={addr} name={name} how={how} />;
    case "down":
      return <ConsoleAway addr={addr} text={tr("console_away_hint")} wake />;
    default:
      return null;
  }
}
