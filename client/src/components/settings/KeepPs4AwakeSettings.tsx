import { Card } from "../Card";
import { SegmentedControl } from "../SegmentedControl";
import { KEEP_PS4_AWAKE, type KeepPs4Awake } from "../../lib/keepPs4Awake";
import { useTr } from "../../state/lang";
import { useSettings } from "../../state/settings";

/** Settings › This PS4: whether the app keeps the PS4 out of rest mode (state/keepPs4Awake.ts). */
export function KeepPs4AwakeSettings() {
  const tr = useTr();
  const mode = useSettings((s) => s.keepPs4Awake);
  const set = useSettings((s) => s.set);
  return (
    <Card title={tr("keep_ps4_awake_mode")}>
      <div className="flex flex-col gap-3" data-testid="keep-ps4-awake">
        <SegmentedControl
          className="self-start"
          ariaLabel={tr("keep_ps4_awake_mode")}
          value={mode}
          onChange={(v) => set({ keepPs4Awake: v as KeepPs4Awake })}
          segments={KEEP_PS4_AWAKE.map((m) => ({ value: m, label: tr(`keep_awake_mode_${m}`) }))}
        />
        <p className="text-xs text-[var(--color-muted)]">{tr("keep_ps4_awake_mode_hint")}</p>
      </div>
    </Card>
  );
}
