import { useEffect, useState } from "react";
import { Card } from "../Card";
import { Toggle } from "../Toggle";
import { isMobile } from "../../lib/platform";
import { isTauriEnv } from "../../lib/tauriEnv";
import { canKeepAwake } from "../../state/keepAwake";
import { useTr } from "../../state/lang";
import { useSettings } from "../../state/settings";

/** Settings › Keep awake: the whole time the app is open. Jobs do it by themselves. */
export function KeepAwakeSettings() {
  const tr = useTr();
  const on = useSettings((s) => s.keepAwake);
  const set = useSettings((s) => s.set);
  const [can, setCan] = useState(true);
  useEffect(() => {
    void canKeepAwake().then(setCan);
  }, []);
  // A phone or a browser can only keep its own screen on.
  const screen = isMobile() || !isTauriEnv();
  return (
    <Card title={tr(screen ? "keep_awake_mobile" : "keep_awake")}>
      <Toggle
        checked={on && can}
        disabled={!can}
        onChange={(keepAwake) => set({ keepAwake })}
        label={tr(screen ? "keep_awake_on_mobile" : "keep_awake_on")}
        hint={tr(!can ? "keep_awake_unsupported" : screen ? "keep_awake_hint_mobile" : "keep_awake_hint")}
        testId="keep-awake"
      />
    </Card>
  );
}
