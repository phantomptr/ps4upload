/**
 * The PS4's power, on Home and on its card in Connection (like the sibling app's power panel):
 * Rest mode, restart and shut down, each after asking. Rest mode is tried on a PS4 (the
 * helper's standby call); restart and shut down are not yet, and say so. A restart ends the
 * jailbreak: the helper has to be sent again. Wake & sign in (WakeSignIn) wakes it through its
 * Remote Play pairing; otherwise waking it is the PS4's power or PS button.
 */
import { useState } from "react";
import { Moon, Power, PowerOff, RotateCcw } from "lucide-react";
import { powerControl } from "../api/engine";
import { useActivity } from "../state/activity";
import { useTr } from "../state/lang";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";
import { WakeSignIn } from "./WakeSignIn";

export function PowerCard({ addr, name, up }: { addr: string; name: string; up: boolean }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const running = useActivity((s) => s.entries.some((e) => e.outcome === "running" && e.addr === addr));
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);

  const act = async (op: "rest" | "reboot" | "off") => {
    const label = tr(op === "rest" ? "power_action_standby" : op === "reboot" ? "power_action_reboot" : "power_action_shutdown");
    const body = tr(op === "rest" ? "power_confirm_standby_ps4" : op === "reboot" ? "power_confirm_reboot_ps4" : "power_confirm_off_ps4", { name });
    const ok = await confirm({
      title: tr("power_confirm_title", { kind: label }),
      body: body + (running ? `\n\n${tr("power_busy_ps4")}` : ""),
      confirmLabel: label,
      danger: running || op !== "rest",
    });
    if (!ok) return;
    setBusy(true);
    setNote(null);
    logAction(`power: ${op}`);
    try {
      await powerControl(addr, op);
      setNote({ ok: true, text: tr(op === "rest" ? "power_rest_sent" : op === "reboot" ? "power_reboot_sent" : "power_off_sent") });
    } catch (e) {
      setNote({ ok: false, text: errorText(tr, e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card title={tr("power_control_title_ps4")} icon={Power}>
      <div className="flex flex-wrap items-center gap-2">
        <Button size="sm" loading={busy} leftIcon={<Moon className="h-3.5 w-3.5" aria-hidden />} disabled={!up || busy} onClick={() => void act("rest")}>
          {tr("power_action_standby")}
        </Button>
        <Button size="sm" leftIcon={<RotateCcw className="h-3.5 w-3.5" aria-hidden />} disabled={!up || busy} onClick={() => void act("reboot")}>
          {tr("power_action_reboot")}
        </Button>
        <Button size="sm" variant="danger" leftIcon={<PowerOff className="h-3.5 w-3.5" aria-hidden />} disabled={!up || busy} onClick={() => void act("off")}>
          {tr("power_action_shutdown")}
        </Button>
        <span className="text-xs text-[var(--color-muted)]">{up ? tr("power_wake_ps4_hint") : tr("home_needs_helper")}</span>
      </div>
      {note && (
        <p role={note.ok ? "status" : "alert"} className={`error-text mt-2 text-sm ${note.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
          {note.text}
        </p>
      )}
      <WakeSignIn addr={addr} />
      {dialog}
    </Card>
  );
}
