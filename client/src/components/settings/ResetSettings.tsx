import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Loader2, Trash2 } from "lucide-react";
import { errorText } from "../../lib/errorText";
import { isDesktopApp } from "../../lib/desktop";
import { isPhoneApp } from "../../lib/pickedFiles";
import { useTr } from "../../state/lang";
import { resetAllAppData } from "../../state/userConfig";
import { Button } from "../Button";
import { Card } from "../Card";
import { useConfirm } from "../ConfirmDialog";

/** A phone's web view writes its cleared storage a few seconds later: closed sooner, the old
 *  settings would be back at the next launch. */
const STORAGE_SETTLES_MS = 6000;

/** Settings › Reset: deletes everything PS4Upload keeps on this device (in a browser, what the
 *  browser keeps), after a question that says what goes. Nothing on the PS4 changes. */
export function ResetSettings() {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  /** A phone: deleted, and the app is still to be closed. */
  const [unfinished, setUnfinished] = useState(false);
  const what = tr(isDesktopApp() ? "reset_body" : "reset_body_browser");

  // A phone's engine runs inside the app and still holds its data, so loading the page again would
  // bring it back: the reset ends when the app is closed.
  const finish = async (settled: Promise<unknown>) => {
    const close = await confirm({
      title: tr("reset_mobile_finish_title"),
      body: tr("reset_mobile_finish_body"),
      confirmLabel: tr("reset_mobile_finish_action"),
    });
    if (close) {
      await settled;
      await invoke("app_close_after_reset").catch(() => undefined);
    }
    setBusy(false);
  };

  const reset = async () => {
    if (unfinished) return finish(Promise.resolve());
    const ok = await confirm({
      title: tr("reset_confirm_title"),
      body: what,
      danger: true,
      confirmLabel: tr("reset_confirm_action"),
    });
    if (!ok) return;
    setBusy(true);
    setError("");
    try {
      await resetAllAppData();
    } catch (e) {
      setError(errorText(tr, e));
      setBusy(false);
      return;
    }
    if (isPhoneApp()) {
      setUnfinished(true);
      return finish(new Promise((r) => setTimeout(r, STORAGE_SETTLES_MS)));
    }
    window.location.reload();
  };

  return (
    <Card title={tr("settings_section_reset")}>
      <div className="flex flex-col items-start gap-3">
        <p className="text-sm text-[var(--color-muted)]">{unfinished ? tr("reset_mobile_finish_body") : what}</p>
        <Button variant="danger" onClick={() => void reset()} disabled={busy} data-testid="reset-all">
          {busy ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Trash2 className="h-4 w-4" aria-hidden />}
          {tr(unfinished ? "reset_mobile_finish_action" : "reset_action")}
        </Button>
        {error && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {error}
          </p>
        )}
      </div>
      {dialog}
    </Card>
  );
}
