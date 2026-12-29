import { useEffect, useState } from "react";
import { updateMirrors } from "../../api/update";
import { isIOS } from "../../lib/platform";
import { AUTOMATIC, setUpdateSource, updateSource, updateSourceName } from "../../lib/updateSource";
import { useTr } from "../../state/lang";
import { Select } from "../Select";

/** The places besides GitHub this app can update from. Empty: nothing to choose or to name. */
export function useUpdateMirrors(): string[] {
  const [mirrors, setMirrors] = useState<string[]>([]);
  useEffect(() => {
    // The iPhone app can't install an update: its button opens GitHub's file in the browser.
    if (isIOS()) return;
    let gone = false;
    updateMirrors().then(
      (found) => {
        if (!gone && Array.isArray(found)) setMirrors(found);
      },
      () => {
        // An app shell without the command: only GitHub.
      },
    );
    return () => {
      gone = true;
    };
  }, []);
  return mirrors;
}

/** "Update from": Automatic, GitHub or a mirror. Counts from the next check or download on. */
export function UpdateSourceSetting({ mirrors, prerelease }: { mirrors: string[]; prerelease: boolean }) {
  const tr = useTr();
  const [stored, setStored] = useState(updateSource);
  if (!mirrors.length) return null;
  const places = ["github", ...mirrors];
  return (
    <Select
      label={tr("update_from_label")}
      hint={
        prerelease
          ? tr("update_from_prerelease_hint")
          : tr("update_from_hint", { mirrors: mirrors.map(updateSourceName).join(", ") })
      }
      disabled={prerelease}
      value={!prerelease && places.includes(stored) ? stored : AUTOMATIC}
      onChange={(e) => {
        setUpdateSource(e.target.value);
        setStored(e.target.value);
      }}
      options={[
        { value: AUTOMATIC, label: tr("update_from_auto") },
        ...places.map((id) => ({ value: id, label: updateSourceName(id) })),
      ]}
      block={false}
      data-testid="update-from"
    />
  );
}

/** Where this update comes from, and that it isn't the place that was chosen. */
export function UpdateSourceLine({
  mirrors,
  source,
  prerelease,
}: {
  mirrors: string[];
  source: string | undefined;
  prerelease: boolean;
}) {
  const tr = useTr();
  if (!mirrors.length || !source) return null;
  const chosen = updateSource();
  const other = !prerelease && ["github", ...mirrors].includes(chosen) && chosen !== source;
  return (
    <div className="text-xs text-[var(--color-muted)]" data-testid="update-source">
      {other
        ? tr("update_from_other", { chosen: updateSourceName(chosen), source: updateSourceName(source) })
        : tr("update_from_source", { source: updateSourceName(source) })}
    </div>
  );
}
