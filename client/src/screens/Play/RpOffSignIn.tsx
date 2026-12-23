import { useEffect, useState } from "react";
import { useNavigate } from "react-router";

import { foregroundSlot, npState, signInThere } from "../../api/npSignin";
import { Button } from "../../components";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useTr } from "../../state/lang";

/** Whether the user signed in on this console shows as signed in to PlayStation Network: true,
 *  false, or null when it can't be read (no helper on it, an older helper). Read once per `key`,
 *  only while its helper answers. */
export function useConsoleSignedIn(host: string | null, key: unknown): boolean | null {
  const here = useConsoleRuntime(host).light === "up";
  const [signedIn, setSignedIn] = useState<boolean | null>(null);
  useEffect(() => {
    setSignedIn(null);
    if (!host || !here || !key) return;
    let live = true;
    void (async () => {
      const slot = await foregroundSlot(host, { quiet: true }).catch(() => 0);
      const np = slot > 0 ? await npState(host, slot, { quiet: true }).catch(() => null) : null;
      if (live) setSignedIn(np ? signInThere(np) : null);
    })();
    return () => {
      live = false;
    };
  }, [host, here, key]);
  return signedIn;
}

/** The title for a start refused because Remote Play is off (80108b12), when the account is not
 *  signed in: that comes first. */
export function rpOffNotSignedInText(tr: ReturnType<typeof useTr>): string {
  return tr(
    "rp_err_rp_off_signin",
    undefined,
    "Remote Play is off, and the PS4 keeps its Enable Remote Play option greyed out until the account shows as signed in to PlayStation Network. Do the sign-in step in Play › Set up first, restart the PS4, then turn Remote Play on.",
  );
}

/** One press to the sign-in step of Play › Set up. */
export function OpenSignInStep() {
  const tr = useTr();
  const navigate = useNavigate();
  return (
    <Button size="sm" variant="primary" onClick={() => void navigate("/play/setup?step=signin")} data-testid="rp-err-open-signin">
      {tr("play_setup_open_signin", undefined, "Open the sign-in step")}
    </Button>
  );
}
