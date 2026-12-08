import { useEffect } from "react";
import { Card } from "../Card";
import { Toggle } from "../Toggle";
import { useTr } from "../../state/lang";
import { trayPossible, useTrayStore, type TrayLabels } from "../../state/tray";

const isMac = () => typeof navigator !== "undefined" && /Macintosh|Mac OS X/.test(navigator.userAgent);

/** The tray menu's words, in the app's language. */
export function useTrayLabels(): TrayLabels {
  const tr = useTr();
  return { show: tr("tray_show"), quit: tr("tray_quit"), tooltip: "PS4Upload" };
}

/** Tells the shell the saved switches at start and whenever the language changes (AppShell). */
export function useTrayApply(): void {
  // Keyed on the words themselves: a language's strings arrive a moment after it is chosen.
  const { show, quit, tooltip } = useTrayLabels();
  useEffect(() => {
    if (trayPossible()) void useTrayStore.getState().apply({ show, quit, tooltip });
  }, [show, quit, tooltip]);
}

/** Settings › Keep running in the background. The desktop app only. */
export function TraySettings() {
  const tr = useTr();
  const labels = useTrayLabels();
  const { minimize, close, available, error, set } = useTrayStore();
  if (!trayPossible()) return null;
  const mac = isMac();
  return (
    <Card title={tr("tray_title")}>
      <div className="flex flex-col gap-3">
        <Toggle
          checked={close}
          disabled={available === false}
          onChange={(checked) => void set({ close: checked }, labels)}
          label={tr(mac ? "tray_close_mac" : "tray_close")}
          hint={tr(mac ? "tray_close_mac_hint" : "tray_close_hint")}
        />
        {!mac && (
          <Toggle
            checked={minimize}
            disabled={available === false}
            onChange={(checked) => void set({ minimize: checked }, labels)}
            label={tr("tray_minimize")}
            hint={tr("tray_minimize_hint")}
          />
        )}
        {available === false && <p className="text-xs text-[var(--color-warn)]">{tr("tray_unavailable")}</p>}
        {error && <p className="text-xs text-[var(--color-bad)]">{error}</p>}
      </div>
    </Card>
  );
}
