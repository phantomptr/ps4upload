/**
 * Connection › Devices (/connection?tab=devices): the phones, computers and Docker setups that use
 * the PS4 on show, and whether a new one has to be let in.
 */
import { MonitorSmartphone } from "lucide-react";
import { EmptyState } from "../components";
import { PageHeader } from "../components/Card";
import { DevicesSection } from "../components/DevicesSection";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { useConsoleRuntime } from "../state/consoleStatus";
import type { SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

export default function Devices() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("mesh_devices")} icon={MonitorSmartphone} description={tr("mesh_devices_subtitle")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <DevicesView key={ps4.addr} ps4={ps4} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function DevicesView({ ps4 }: { ps4: SavedConsole }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(ps4.addr);
  if (light !== "up" && light !== "unknown")
    return <EmptyState icon={MonitorSmartphone} title={tr("mesh_need_helper")} body={tr("mesh_need_helper_body")} />;
  return <DevicesSection addr={ps4.addr} name={ps4.name || tr("ps4_default_name")} />;
}
