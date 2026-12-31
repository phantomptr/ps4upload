/** Letting GoldHEN start the helper itself at every boot: the one-file helper put into the folder its
 *  LaunchPad lists, and what to press there. The app keeps that copy at its own version. */
import { useEffect, useState } from "react";
import { Upload } from "lucide-react";
import { getGoldhenHelper, putGoldhenHelper } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { HELPER_BIN } from "./HelperFiles";

export function GoldhenHelper({ addr }: { addr: string }) {
  const tr = useTr();
  const [there, setThere] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let gone = false;
    getGoldhenHelper(addr, { quiet: true }).then(
      (on) => !gone && setThere(on),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [addr]);

  const put = async () => {
    setBusy(true);
    setError("");
    logAction("setup: the helper for GoldHEN's LaunchPad");
    try {
      setThere(await putGoldhenHelper(addr));
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="flex flex-col items-start gap-2 rounded-[var(--radius-field)] border border-[var(--glass-edge)] p-3 text-sm" data-testid="goldhen-helper">
      <span className="font-medium">{tr("goldhen_helper_title")}</span>
      <p className="text-[var(--color-muted)]">
        {tr("goldhen_helper_steps", { name: HELPER_BIN })} {tr("np_untested")}
      </p>
      <Button onClick={() => void put()} loading={busy} leftIcon={<Upload className="h-4 w-4" aria-hidden />}>
        {tr(there ? "goldhen_helper_again" : "goldhen_helper_put")}
      </Button>
      {there && !busy && (
        <p role="status" className="text-[var(--color-good)]">
          {tr("goldhen_helper_there", { name: HELPER_BIN })}
        </p>
      )}
      {error && (
        <p role="alert" className="error-text text-[var(--color-bad)]">
          {error}
        </p>
      )}
    </div>
  );
}
