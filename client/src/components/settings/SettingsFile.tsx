import { useEffect, useState } from "react";
import { FileJson } from "lucide-react";
import { useTr } from "../../state/lang";
import { userConfigPath } from "../../state/userConfig";

/** Settings › Storage: the file the settings are kept in (the desktop and phone apps). */
export function SettingsFile() {
  const tr = useTr();
  const [file, setFile] = useState<string | null>(null);
  useEffect(() => {
    void userConfigPath().then(setFile);
  }, []);
  return (
    <div className="flex items-start gap-3 text-sm">
      <FileJson size={14} className="mt-0.5 shrink-0 text-[var(--color-muted)]" aria-hidden />
      <div className="min-w-0 flex-1">
        <p className="font-medium">{tr("settings_file")}</p>
        <p className="mt-0.5 text-xs text-[var(--color-muted)]">{tr("settings_file_hint")}</p>
        <p dir="ltr" className="mt-2 truncate rounded-[var(--radius-field)] bg-[var(--color-surface)] px-2 py-1 font-mono text-xs">
          {file ?? "…"}
        </p>
      </div>
    </div>
  );
}
