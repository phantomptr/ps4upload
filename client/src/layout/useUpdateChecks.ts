import { useEffect } from "react";
import { isDesktopApp } from "../lib/desktop";
import { startUpdateChecks, useUpdateStore } from "../state/update";
import { useWebUpdateStore } from "../state/webUpdate";

/** After the first paint: the check is a request to GitHub. */
const CHECK_DELAY_MS = 1500;

/** Mounted once by the shell: the checks the app makes by itself. A browser's page updates with
 *  its engine, which is asked once. */
export function useUpdateChecks(): void {
  useEffect(() => {
    let stop: (() => void) | null = null;
    const id = setTimeout(() => {
      if (!isDesktopApp()) {
        if (useUpdateStore.getState().autoCheckEnabled) void useWebUpdateStore.getState().load();
      } else stop = startUpdateChecks(() => useUpdateStore.getState().ensureChecked());
    }, CHECK_DELAY_MS);
    return () => {
      clearTimeout(id);
      stop?.();
    };
  }, []);
}
