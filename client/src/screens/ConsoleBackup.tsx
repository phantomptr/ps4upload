/**
 * Backup & Restore (/console-backup): copies everything needed to set a PS4 up again after a reset
 * (saves, users and their account IDs, settings, the home screen's lists) to this computer, with
 * a checklist for putting it back; what another PS4 doesn't have, copied to it (`?tab=match`); and
 * what to do when the PS4 won't start (`?tab=guide`).
 */
import { ArchiveRestore, GitCompareArrows, LifeBuoy } from "lucide-react";
import { useSearchParams } from "react-router";
import { PageHeader } from "../components/Card";
import { ConsoleBackup as BackupCard } from "../components/ConsoleBackup";
import { ConsoleMatch } from "../components/ConsoleMatch";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { SafeModeGuide } from "../components/SafeModeGuide";
import { Tabs, tabId } from "../components/Tabs";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

export default function ConsoleBackup() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  const [params, setParams] = useSearchParams();
  const asked = params.get("tab");
  const tab = asked === "guide" || asked === "match" ? asked : "backup";
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_console_backup")} icon={ArchiveRestore} description={tr("cbackup_intro")} />
      <Tabs
        tabs={[
          { id: "backup", label: tr("cb_tab_backup"), icon: ArchiveRestore },
          { id: "match", label: tr("cb_tab_match"), icon: GitCompareArrows },
          { id: "guide", label: tr("cb_tab_guide"), icon: LifeBuoy },
        ]}
        value={tab}
        onChange={(id) => setParams(id === "backup" ? {} : { tab: id }, { replace: true })}
        ariaLabel={tr("nav_console_backup")}
        idPrefix="cbackup"
        panelId="cbackup-panel"
      />
      <div id="cbackup-panel" role="tabpanel" aria-labelledby={tabId("cbackup", tab)} className="flex flex-col gap-4">
        {tab === "guide" ? (
          <SafeModeGuide />
        ) : ps4 ? (
          <>
            <ConsoleLine name={ps4.name} addr={ps4.addr} />
            {tab === "match" ? <ConsoleMatch key={ps4.addr} ps4={ps4} /> : <BackupCard key={ps4.addr} addr={ps4.addr} />}
          </>
        ) : (
          <NeedConsole />
        )}
      </div>
    </div>
  );
}
