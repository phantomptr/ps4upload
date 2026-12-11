import { useId } from "react";
import { Zap } from "lucide-react";
import { Select } from "../Select";
import { KEEP_PS4_AWAKE, type KeepPs4Awake } from "../../lib/keepPs4Awake";
import { useTr } from "../../state/lang";
import { useConsoleSettings, useConsoleSettingsStore } from "../../state/consoleSettings";

/** Settings › This PS4: whether the app keeps the PS4 out of rest mode (state/keepPs4Awake.ts). */
export function KeepPs4AwakeSettings({ addr }: { addr: string }) {
  const tr = useTr();
  const id = useId();
  const mode = useConsoleSettings(addr).keepPs4Awake;
  const set = useConsoleSettingsStore((s) => s.set);
  return (
    <div className="text-sm" data-testid="keep-ps4-awake">
      <label htmlFor={id} className="flex items-center gap-2 font-medium">
        <Zap size={14} aria-hidden />
        {tr("keep_ps4_awake_mode")}
      </label>
      <Select
        id={id}
        value={mode}
        onChange={(e) => set(addr, { keepPs4Awake: e.target.value as KeepPs4Awake })}
        options={KEEP_PS4_AWAKE.map((m) => ({ value: m, label: tr(`keep_awake_mode_${m}`) }))}
        block={false}
        className="mt-1 text-xs"
      />
      <p className="mt-0.5 text-xs text-[var(--color-muted)]">{tr("keep_ps4_awake_mode_hint")}</p>
    </div>
  );
}
