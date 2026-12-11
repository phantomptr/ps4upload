import { useState } from "react";
import { AlertTriangle } from "lucide-react";
import { Button } from "../Button";
import { useOnChange } from "../../lib/useOnChange";
import { useTr } from "../../state/lang";
import { parseExtraPorts, type TailnetEnable, type TailnetExtraPorts } from "../../api/tailnet";

/** What is wrong with the typed list, in words ("" when it is fine). */
export function portsProblem(tr: ReturnType<typeof useTr>, text: string): string {
  const p = parseExtraPorts(text);
  if (p.ok) return "";
  if (p.err === "reserved")
    return tr("tn_ports_reserved", { port: p.port ?? 0 });
  if (p.err === "too_many") return tr("tn_ports_too_many");
  return tr("tn_ports_bad");
}

/** "Also reach these ports on the PS4 over Tailscale" (off by default): a list of TCP ports, or
 *  every TCP port (with a warning), and the FTP passive helper for port 2121. Only the devices
 *  allowed above get in, the same as for Remote Play. Nothing from an older helper. */
export function ExtraPortsSection({
  ports,
  busy,
  onSave,
}: {
  ports: TailnetExtraPorts | undefined;
  busy: boolean;
  onSave: (opts: TailnetEnable) => void;
}) {
  const tr = useTr();
  const saved = ports?.list ?? "";
  const [text, setText] = useState(saved);
  useOnChange(saved, () => setText(saved));
  if (!ports) return null;
  const parsed = parseExtraPorts(text);
  const problem = portsProblem(tr, text);
  const changed = parsed.ok && parsed.list !== saved;
  return (
    <div className="mt-1 flex flex-col gap-1 border-t border-[var(--glass-edge)] pt-2 text-xs" data-testid="tailnet-ports">
      <span className="font-semibold">{tr("tn_ports_title")}</span>
      <p className="text-[var(--color-muted)]">
        {tr("tn_ports_help")}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <input
          className="min-w-[10rem] flex-1 rounded border border-[var(--glass-edge)] bg-transparent px-2 py-1"
          value={text}
          placeholder="2121, 8084"
          inputMode="text"
          spellCheck={false}
          disabled={busy || ports.all}
          aria-label={tr("tn_ports_title")}
          onChange={(e) => setText(e.target.value)}
          data-testid="tailnet-ports-list"
        />
        <Button
          size="sm"
          variant="secondary"
          disabled={busy || ports.all || !changed}
          onClick={() => parsed.ok && onSave({ extra_ports: parsed.list })}
          data-testid="tailnet-ports-save"
        >
          {tr("tn_ports_save")}
        </Button>
      </div>
      {problem && !ports.all ? (
        <p className="text-[var(--color-bad)]" data-testid="tailnet-ports-problem">
          {problem}
        </p>
      ) : null}
      <label className="flex items-center gap-1.5">
        <input
          type="checkbox"
          checked={ports.all}
          disabled={busy}
          onChange={(e) => onSave({ all_ports: e.target.checked })}
          data-testid="tailnet-ports-all"
        />
        {tr("tn_ports_all")}
      </label>
      {ports.all ? (
        <p className="flex items-start gap-1 text-[var(--color-warn)]" data-testid="tailnet-ports-all-warn">
          <AlertTriangle size={12} className="mt-px shrink-0" />
          {tr("tn_ports_all_warn")}
        </p>
      ) : null}
      <label className="flex items-center gap-1.5">
        <input
          type="checkbox"
          checked={ports.ftp}
          disabled={busy}
          onChange={(e) => onSave({ ftp_pasv: e.target.checked })}
          data-testid="tailnet-ports-ftp"
        />
        {tr("tn_ports_ftp")}
      </label>
      <p className="text-[var(--color-muted)]">
        {tr("tn_ports_ftp_hint")}
      </p>
      {ports.on ? (
        <p className="text-[var(--color-muted)]" data-testid="tailnet-ports-counts">
          {tr("tn_ports_counts", { active: ports.active, total: ports.total, refused: ports.refused })}
        </p>
      ) : null}
    </div>
  );
}
