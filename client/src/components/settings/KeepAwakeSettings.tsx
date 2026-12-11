import { useEffect, useState } from "react";
import { Moon } from "lucide-react";
import { Toggle } from "../Toggle";
import { isMobile } from "../../lib/platform";
import { isTauriEnv } from "../../lib/tauriEnv";
import { canKeepAwake } from "../../state/keepAwake";
import { useTr } from "../../state/lang";
import { useSettings } from "../../state/settings";

/** A phone or a browser can only keep its own screen on. */
export const keepsScreenOnly = () => isMobile() || !isTauriEnv();

/** Settings › Keep awake: the whole time the app is open. Jobs do it by themselves. */
export function KeepAwakeSettings() {
  const tr = useTr();
  const on = useSettings((s) => s.keepAwake);
  const set = useSettings((s) => s.set);
  const [can, setCan] = useState(true);
  useEffect(() => {
    void canKeepAwake().then(setCan);
  }, []);
  const screen = keepsScreenOnly();
  return (
    <Toggle
      checked={on && can}
      disabled={!can}
      onChange={(keepAwake) => set({ keepAwake })}
      label={
        <span className="inline-flex items-center gap-2 font-medium">
          <Moon size={14} aria-hidden />
          {tr(screen ? "keep_awake_on_mobile" : "keep_awake_on")}
        </span>
      }
      hint={tr(!can ? "keep_awake_unsupported" : screen ? "keep_awake_hint_mobile" : "keep_awake_hint")}
      testId="keep-awake"
    />
  );
}
