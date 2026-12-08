import { useEffect, useState } from "react";
import { TriangleAlert } from "lucide-react";
import { Card } from "../Card";
import { Toggle } from "../Toggle";
import { errorText } from "../../lib/errorText";
import { useExperimental } from "../../state/experimental";
import { useTr } from "../../state/lang";

/** Settings › Experimental: features that can go wrong on the PS4, kept by the engine. */
export function ExperimentalSettings() {
  const tr = useTr();
  const launchGames = useExperimental((s) => s.launchGames);
  const deleteUsers = useExperimental((s) => s.deleteUsers);
  const error = useExperimental((s) => s.error);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    void useExperimental.getState().load();
  }, []);
  return (
    <Card
      title={
        <span className="flex items-center gap-2">
          {tr("experimental_title")}
          <TriangleAlert className="h-4 w-4 text-[var(--color-warn)]" aria-hidden />
        </span>
      }
    >
      <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("experimental_hint")}</p>
      <Toggle
        checked={launchGames === true}
        disabled={launchGames === null || busy}
        onChange={(on) => {
          setBusy(true);
          void useExperimental
            .getState()
            .setLaunchGames(on)
            .finally(() => setBusy(false));
        }}
        label={tr("experimental_launch")}
        hint={tr("experimental_launch_hint")}
        testId="experimental-launch"
      />
      <Toggle
        checked={deleteUsers === true}
        disabled={deleteUsers === null || busy}
        onChange={(on) => {
          setBusy(true);
          void useExperimental
            .getState()
            .setDeleteUsers(on)
            .finally(() => setBusy(false));
        }}
        label={tr("experimental_delete_users")}
        hint={tr("experimental_delete_users_hint")}
        testId="experimental-delete-users"
      />
      {error != null && (
        <p role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {errorText(tr, error)}
        </p>
      )}
    </Card>
  );
}
