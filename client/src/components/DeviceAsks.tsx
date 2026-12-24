import { ShieldCheck } from "lucide-react";
import type { MeshAsk } from "../api/mesh";
import { useTr } from "../state/lang";
import { Button } from "./Button";

/** "Pixel wants to use Living room: Allow / Decline", a line for each device that waits to be let
 *  in on a PS4 (its card, Connection › Devices, and the invite). */
export function DeviceAsks({
  asks,
  consoleName,
  busy,
  onAnswer,
  testId,
}: {
  asks: readonly MeshAsk[];
  consoleName: string;
  busy: boolean;
  onAnswer: (op: "allow" | "decline", id: string) => void;
  testId: string;
}) {
  const tr = useTr();
  return asks.map((a) => (
    <div
      key={a.id}
      className="flex flex-wrap items-center gap-2 rounded-[var(--radius-field)] bg-[var(--color-accent-soft)] px-3 py-2 text-sm"
      data-testid={testId}
    >
      <ShieldCheck className="h-4 w-4 shrink-0 text-[var(--color-accent-bright)]" aria-hidden />
      <span className="min-w-0 flex-1 basis-40 [overflow-wrap:anywhere]">
        {tr("cs_ask_line", { device: a.name || a.ip || tr("mesh_another_device"), console: consoleName })}
      </span>
      <Button size="sm" variant="primary" disabled={busy} onClick={() => onAnswer("allow", a.id)}>
        {tr("cs_ask_allow")}
      </Button>
      <Button size="sm" variant="ghost" disabled={busy} onClick={() => onAnswer("decline", a.id)}>
        {tr("cs_ask_decline")}
      </Button>
    </div>
  ));
}
