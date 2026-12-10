/**
 * Console backup (/console-backup): copies everything needed to set a PS4 up again after a reset
 * (saves, users and their account IDs, settings, the home screen's lists) to this computer, with
 * a checklist for putting it back. Its own screen; Users links here.
 */
import { ArchiveRestore } from "lucide-react";
import { PageHeader } from "../components/Card";
import { ConsoleBackup as BackupCard } from "../components/ConsoleBackup";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

export default function ConsoleBackup() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_console_backup")} icon={ArchiveRestore} description={tr("cbackup_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <BackupCard key={ps4.addr} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}
