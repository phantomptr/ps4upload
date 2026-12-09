/**
 * The PS4's power, on Home and on its card in Connection (like the sibling app's power panel):
 * Rest mode, after asking. Rest mode is the one power action tried on a PS4 (the helper's
 * standby call); restart and shut down are left out until they are. Waking it again is the PS4's
 * power or PS button.
 */
import { useState } from "react";
import { Moon, Power } from "lucide-react";
import { powerControl } from "../api/engine";
import { useActivity } from "../state/activity";
import { useTr } from "../state/lang";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";

export function PowerCard({ addr, name, up }: { addr: string; name: string; up: boolean }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const running = useActivity((s) => s.entries.some((e) => e.outcome === "running" && e.addr === addr));
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);

  const rest = async () => {
    const ok = await confirm({
      title: tr("power_confirm_title", { kind: tr("power_action_standby") }),
      body: tr("power_confirm_standby_ps4", { name }) + (running ? `\n\n${tr("power_busy_ps4")}` : ""),
      confirmLabel: tr("power_action_standby"),
      danger: running,
    });
    if (!ok) return;
    setBusy(true);
    setNote(null);
    logAction("power: rest");
    try {
      await powerControl(addr, "rest");
      setNote({ ok: true, text: tr("power_rest_sent") });
    } catch (e) {
      setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title={tr("power_control_title_ps4")} icon={Power}>
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" loading={busy} leftIcon={<Moon className="h-3.5 w-3.5" aria-hidden />} disabled={!up || busy} onClick={() => void rest()}>
          {tr("power_action_standby")}
        </Button>
        <span className="text-xs text-[var(--color-muted)]">{up ? tr("power_wake_ps4_hint") : tr("home_needs_helper")}</span>
      </div>
      {note && (
        <p role={note.ok ? "status" : "alert"} className={`error-text mt-2 text-sm ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
          {note.text}
        </p>
      )}
      {dialog}
    </Card>
  );
}
