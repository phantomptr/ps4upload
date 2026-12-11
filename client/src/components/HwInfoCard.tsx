// The PS4's hardware details: processor, cores, memory, system software and time since it
// started, as the helper reads them (`hw.info`). A helper from before it says nothing here.
// Not tried on a PS4 yet.

import { useEffect, useState } from "react";
import { Cpu } from "lucide-react";
import { getHwInfo, systemSoftware, type HwInfo } from "../api/folderSizes";
import { formatBytes, formatDuration } from "../lib/format";
import { useTr } from "../state/lang";
import { Card } from "./Card";

export function HwInfoCard({ addr, enabled }: { addr: string; enabled: boolean }) {
  const tr = useTr();
  const [info, setInfo] = useState<HwInfo | null>(null);
  useEffect(() => {
    if (!enabled) return;
    let gone = false;
    getHwInfo(addr, { quiet: true })
      .then((i) => !gone && setInfo(i))
      .catch(() => undefined);
    return () => {
      gone = true;
    };
  }, [addr, enabled]);
  if (!enabled || !info) return null;
  const fw = systemSoftware(info.sdkVersion);
  const rows: Array<[string, string]> = [];
  if (fw) rows.push([tr("hw_info_system"), fw]);
  if (info.model) rows.push([tr("hw_info_cpu"), info.model]);
  if (info.cpus) rows.push([tr("hw_info_cores"), String(info.cpus)]);
  if (info.memory) rows.push([tr("hw_info_memory"), formatBytes(info.memory)]);
  if (info.uptimeS !== null) rows.push([tr("hw_info_uptime"), formatDuration(info.uptimeS)]);
  if (info.load) rows.push([tr("hw_load_avg"), info.load.map((n) => n.toFixed(2)).join(" / ")]);
  if (rows.length === 0) return null;
  return (
    <Card title={tr("hw_info_title")} icon={Cpu}>
      <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm" data-testid="hw-info">
        {rows.map(([k, v]) => (
          <div key={k} className="contents">
            <dt className="text-[var(--color-muted)]">{k}</dt>
            <dd dir="ltr">
              {v}
            </dd>
          </div>
        ))}
      </dl>
    </Card>
  );
}
