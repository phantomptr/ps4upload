import type { ReactNode } from "react";
import { Cable, MonitorSmartphone, Stethoscope } from "lucide-react";
import { useSearchParams } from "react-router";
import { Tabs, tabId } from "../components/Tabs";
import { useTr } from "../state/lang";

export type ConnectTab = "consoles" | "devices" | "health";

/** The tab `?tab=` asks for: Devices, Health, else the consoles list. */
export function connectTabOf(param: string | null): ConnectTab {
  return param === "devices" || param === "health" ? param : "consoles";
}

/**
 * Connection: reaching the PS4, as views of one screen (`?tab=`): the consoles (adding one,
 * sending the helper), the devices that use the PS4, and Health (the common problems the app checks for, the network check and
 * a speed test).
 */
export function ConnectHub({ consoles, devices, health }: { consoles: ReactNode; devices: ReactNode; health: ReactNode }) {
  const tr = useTr();
  const [params, setParams] = useSearchParams();
  const tab = connectTabOf(params.get("tab"));
  const show = (next: string) => {
    if (next === tab) return;
    const q = new URLSearchParams(params);
    if (next === "consoles") q.delete("tab");
    else q.set("tab", next);
    setParams(q);
  };
  const label = tr("nav_connection");
  return (
    <>
      <div className="app-page-tabs">
        <Tabs
          ariaLabel={label}
          value={tab}
          onChange={show}
          idPrefix="connect"
          panelId="connect-panel"
          tabs={[
            { id: "consoles", icon: Cable, label: tr("connect_tab_consoles") },
            { id: "devices", icon: MonitorSmartphone, label: tr("mesh_devices") },
            { id: "health", icon: Stethoscope, label: tr("connect_tab_health") },
          ]}
        />
      </div>
      <div id="connect-panel" role="tabpanel" aria-labelledby={tabId("connect", tab)}>
        {tab === "devices" ? devices : tab === "health" ? health : consoles}
      </div>
    </>
  );
}
