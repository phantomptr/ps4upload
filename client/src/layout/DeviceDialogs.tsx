import { HelperSendDialogs } from "../components/HelperSendDialogs";
import { PairingDialog } from "../components/PairingDialog";
import { Suspense } from "react";
import { lazyWithReload } from "../lib/lazyWithReload";
import { FriendsGuard } from "./FriendsGuard";
import { ConsoleAsks } from "./ConsoleAsks";

// Play's own code, fetched after the first screen.
const PlayAsks = lazyWithReload(() => import("./PlayAsks"));

/** What the app may ask over any screen about the devices that use a PS4. */
export function DeviceDialogs() {
  return (
    <>
      <ConsoleAsks />
      <FriendsGuard />
      <Suspense fallback={null}>
        <PlayAsks />
      </Suspense>
      <PairingDialog />
      <HelperSendDialogs />
    </>
  );
}
