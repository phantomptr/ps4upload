import { useNavigate } from "react-router";

import { Card } from "../Card";
import { Toggle } from "../Toggle";
import { useTr } from "../../state/lang";
import { useIsTv, useTvModeStore, useTvModeWanted } from "../../state/tvMode";

/** Settings › App › TV mode: on by itself on a TV, a switch everywhere. Turning it on goes
 *  straight to TV mode's home. */
export function TvModeSettings() {
  const tr = useTr();
  const navigate = useNavigate();
  const tv = useIsTv();
  const wanted = useTvModeWanted();
  const setPref = useTvModeStore((s) => s.setPref);
  return (
    <Card title={tr("tv_mode")}>
      <Toggle
        checked={wanted}
        testId="settings-tv-mode"
        onChange={(on) => {
          // Back to "by itself" when the choice is what this device does anyway.
          setPref(on === tv ? null : on);
          if (on) navigate("/tv");
        }}
        label={tr("tv_mode_label")}
        hint={tv ? tr("tv_mode_hint_tv") : tr("tv_mode_hint")}
      />
    </Card>
  );
}
