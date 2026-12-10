import { useEffect, useState } from "react";
import { Button } from "../components/Button";
import { Callout } from "../components/Callout";
import { localNetworkBlocked, requestLocalNetwork } from "../lib/androidLocalNetwork";
import { scanForConsoles } from "../state/discover";
import { recheckSoon } from "../state/consoleStatus";
import { useTr } from "../state/lang";

/** Android blocks the app from the local network: nothing can reach the PS4 until it is allowed,
 *  so this one stays until it is. */
export function AndroidLocalNetworkBanner() {
  const tr = useTr();
  const [blocked, setBlocked] = useState(() => localNetworkBlocked());
  useEffect(() => {
    const check = () => setBlocked(localNetworkBlocked());
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", check);
    return () => {
      window.removeEventListener("focus", check);
      document.removeEventListener("visibilitychange", check);
    };
  }, []);
  // Android's answer is not told to the page: asked for while the banner is up.
  useEffect(() => {
    if (!blocked) return;
    const id = setInterval(() => {
      if (localNetworkBlocked()) return;
      setBlocked(false);
      // Allowed: the PS4s are there now.
      recheckSoon();
      void scanForConsoles();
    }, 2000);
    return () => clearInterval(id);
  }, [blocked]);
  if (!blocked) return null;
  return (
    <div data-testid="android-local-network">
      <Callout
        tone="error"
        className="mx-3 mt-3 md:mx-6"
        title={tr("android_local_network_title")}
        action={
          <Button size="sm" variant="primary" onClick={() => requestLocalNetwork()}>
            {tr("android_local_network_allow")}
          </Button>
        }
      >
        {tr("android_local_network_body")}
      </Callout>
    </div>
  );
}
