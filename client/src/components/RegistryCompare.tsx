import { useState } from "react";
import { Camera, GitCompare, Loader2 } from "lucide-react";
import { needsNewerHelper, registryDiff, registrySnapshot, type RegistryChange } from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { registryValueText } from "../lib/registry";
import { useTr } from "../state/lang";

const NAME = "app";

/** Find which registry key a PS4 setting is: read the settings, change one on the PS4, read
 *  again and see what changed. Read only: nothing on the PS4 is written. */
export function RegistryCompare({ addr }: { addr: string }) {
  const tr = useTr();
  const [busy, setBusy] = useState<"snap" | "diff" | null>(null);
  const [taken, setTaken] = useState<number | null>(null);
  const [changes, setChanges] = useState<RegistryChange[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [unsupported, setUnsupported] = useState(false);

  const fail = (e: unknown) => {
    if (needsNewerHelper(e)) setUnsupported(true);
    else setError(errorText(tr, e));
  };

  const snap = async () => {
    setBusy("snap");
    setError(null);
    setChanges(null);
    logAction("registry: snapshot");
    try {
      const s = await registrySnapshot(addr, NAME);
      setTaken(s.keys);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  const diff = async () => {
    setBusy("diff");
    setError(null);
    logAction("registry: what changed");
    try {
      setChanges(await registryDiff(addr, NAME, true));
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  return (
    <Card className="lg:col-span-2" title={tr("reg_title")}>
      {unsupported ? (
        <p className="text-sm text-[var(--color-muted)]">{tr("reg_unsupported")}</p>
      ) : (
        <div className="flex flex-col gap-3 text-sm">
          <p className="text-[var(--color-muted)]">{tr("reg_hint")}</p>
          <div className="flex flex-wrap gap-2">
            <Button onClick={() => void snap()} disabled={busy !== null}>
              {busy === "snap" ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Camera className="h-4 w-4" aria-hidden />}
              {tr("reg_snapshot")}
            </Button>
            <Button variant="primary" onClick={() => void diff()} disabled={busy !== null || taken === null}>
              {busy === "diff" ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <GitCompare className="h-4 w-4" aria-hidden />}
              {tr("reg_diff")}
            </Button>
          </div>
          {busy && <p className="text-[var(--color-muted)]">{tr("reg_reading")}</p>}
          {taken !== null && !busy && changes === null && <p>{tr("reg_taken", { n: taken })}</p>}
          {error && (
            <p role="alert" className="error-text text-[var(--color-bad)]">
              {error}
            </p>
          )}
          {changes && changes.length === 0 && <p>{tr("reg_no_changes")}</p>}
          {changes && changes.length > 0 && (
            <ul className="flex flex-col divide-y divide-[var(--color-border)] font-mono text-xs" dir="ltr">
              {changes.map((c) => (
                <li key={c.keyHex} className="flex flex-wrap gap-x-3 py-1.5">
                  <span className="font-semibold">{c.keyHex}</span>
                  <span className="text-[var(--color-muted)]">{tr(`reg_change_${c.change}`)}</span>
                  <span className="min-w-0 break-all">
                    {registryValueText(c.before)} → {registryValueText(c.after)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </Card>
  );
}
