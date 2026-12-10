import { HelperSendDialogs } from "../components/HelperSendDialogs";
import { PairingDialog } from "../components/PairingDialog";
import { ConsoleAsks } from "./ConsoleAsks";

/** What the app may ask over any screen about the devices that use a PS4. */
export function DeviceDialogs() {
  return (
    <>
      <ConsoleAsks />
      <PairingDialog />
      <HelperSendDialogs />
    </>
  );
}
