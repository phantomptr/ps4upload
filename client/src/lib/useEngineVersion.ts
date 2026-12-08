import { useEffect, useState } from "react";
import { getEngineVersion } from "../api/engine";

export type EngineState =
  | { state: "checking" }
  | { state: "up"; version: string }
  | { state: "down" };

/** The engine's version, asked again every `everyMs`. */
export function useEngineVersion(everyMs = 5000): EngineState {
  const [s, setS] = useState<EngineState>({ state: "checking" });
  useEffect(() => {
    let cancelled = false;
    const check = () =>
      getEngineVersion()
        .then((v) => !cancelled && setS({ state: "up", version: v.version }))
        .catch(() => !cancelled && setS({ state: "down" }));
    void check();
    const id = setInterval(check, everyMs);
    return () => {
      cancelled = true;
      clearInterval(id);
    };
  }, [everyMs]);
  return s;
}
