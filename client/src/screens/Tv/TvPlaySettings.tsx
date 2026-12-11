import { useState } from "react";
import { useNavigate } from "react-router";
import { Globe, SlidersHorizontal } from "lucide-react";

import { Button, Dialog } from "../../components";
import { useTr } from "../../state/lang";
import { selfTailnet, viaText, type ConsoleOnTailnet } from "../../state/tailnet";
import type { AppTailnetStatus } from "../../api/tailnet";
import { BitrateSetting, EnhanceSetting, ResFpsSetting, RumbleSetting, SoundSetting } from "../Play/Settings";
import { SettingsDrawer } from "../Play/SettingsDrawer";

/**
 * TV mode's Play settings: the few a TV needs, one press from the console card. Each is
 * the same control as in Play's own settings (screens/Play/Settings.tsx), on the same saved
 * settings; All Play settings opens Play's full panel.
 */
export function TvPlaySettings({
  open,
  onClose,
  running,
  tailnet,
  consoleTailnet,
}: {
  open: boolean;
  onClose: () => void;
  /** A stream is on: what applies only on the next start says so. */
  running: boolean;
  /** This device's Tailscale (the engine's), or null without one. */
  tailnet: AppTailnetStatus | null;
  /** The console on Tailscale, or null. */
  consoleTailnet: ConsoleOnTailnet | null;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const [all, setAll] = useState(false);
  const self = selfTailnet(tailnet);
  const via = self === "on" || self === "system" ? viaText(tr, consoleTailnet) : "";
  return (
    <>
      {open && !all && (
      <Dialog
        onClose={onClose}
        title={tr("rp_settings")}
        titleIcon={<SlidersHorizontal size={18} aria-hidden />}
      >
        <div className="space-y-6" data-testid="tv-settings">
          <ResFpsSetting running={running} />
          <BitrateSetting />
          <EnhanceSetting />
          <SoundSetting />
          <RumbleSetting />
          <section className="space-y-2" data-testid="tv-settings-away">
            <h3 className="flex items-center gap-2 text-sm font-semibold">
              <Globe size={16} aria-hidden />
              {tr("tn_settings_title")}
            </h3>
            {via && <p className="text-sm text-[var(--color-muted)]">{via}</p>}
            <Button
              size="md"
              onClick={() => {
                onClose();
                navigate("/settings?tab=connection#tailscale");
              }}
              data-testid="tv-settings-tailscale"
            >
              {tr("nav_settings")}
            </Button>
          </section>
          <Button size="md" variant="secondary" onClick={() => setAll(true)} data-testid="tv-settings-all">
            {`${tr("rp_settings")}…`}
          </Button>
        </div>
      </Dialog>
      )}
      <SettingsDrawer
        open={open && all}
        onClose={() => setAll(false)}
        running={running}
        layout="side"
        contained={false}
        underBar={false}
        backdrop
      />
    </>
  );
}
