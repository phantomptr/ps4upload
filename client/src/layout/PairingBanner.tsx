import { useLocation } from "react-router";
import { Callout } from "../components/Callout";
import { PairButton } from "../components/PairingDialog";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useTr } from "../state/lang";

/** Screens that say it themselves. */
const SAID_ON = ["/home", "/connection", "/first-run"];

/** The PS4's helper runs but has not let this device in: the way in, on every screen. */
export function PairingBanner({ addr }: { addr: string }) {
  const tr = useTr();
  const { pathname } = useLocation();
  const { light } = useConsoleRuntime(addr);
  if (light !== "pairing" || SAID_ON.includes(pathname)) return null;
  return (
    <Callout tone="warn" className="mx-3 mt-3 md:mx-6" title={tr("session_needs_pairing")} action={<PairButton addr={addr} />} />
  );
}
