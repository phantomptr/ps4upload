/**
 * Logs › Audit log, as on the sibling app: every change made through the engine (uploads,
 * installs, deletes, power, settings), when, on which PS4, who asked (this app, an AI assistant,
 * the install queue, a schedule or Minion, the page in the PS4's browser) and how it ended. Read from GET /api/audit.
 */
import { useCallback, useEffect, useMemo, useState } from "react";
import { RefreshCw, ShieldCheck } from "lucide-react";
import { getAuditLog, type AuditEntry } from "../api/engine";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { EmptyState } from "./EmptyState";
import { ErrorCard } from "./ErrorCard";
import { formatDate } from "../lib/formatDate";

const VIA_KEYS: Record<string, string> = {
  app: "audit_via_app",
  mcp: "audit_via_mcp",
  queue: "audit_via_queue",
  schedule: "audit_via_schedule",
  minion: "audit_via_minion",
};

export function AuditLog() {
  const tr = useTr();
  const [entries, setEntries] = useState<AuditEntry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [via, setVia] = useState<string>("all");
  const load = useCallback(() => {
    setError(null);
    getAuditLog(500, { quiet: true }).then(setEntries, (e: unknown) => setError(errorText(tr, e)));
  }, [tr]);
  useEffect(() => load(), [load]);
  const shown = useMemo(() => (entries ?? []).filter((e) => via === "all" || e.via === via), [entries, via]);

  return (
    <div className="flex flex-col gap-3" data-testid="audit-log">
      <p className="text-sm text-[var(--color-muted)]">{tr("audit_intro")}</p>
      <div className="flex flex-wrap items-center gap-2">
        {["all", "app", "mcp", "queue", "schedule", "minion"].map((v) => (
          <button key={v} type="button" aria-pressed={via === v} onClick={() => setVia(v)} className="chip min-h-8 px-3 text-xs">
            {v === "all" ? tr("audit_via_all") : tr(VIA_KEYS[v])}
          </button>
        ))}
        <Button variant="ghost" size="sm" onClick={load} leftIcon={<RefreshCw className="h-3.5 w-3.5" aria-hidden />}>
          {tr("refresh")}
        </Button>
      </div>
      {error && <ErrorCard words={error} onRetry={load} />}
      {entries && shown.length === 0 && <EmptyState icon={ShieldCheck} title={tr("audit_empty")} />}
      {shown.length > 0 && (
        <div className="overflow-x-auto rounded-[var(--radius-card)] border border-[var(--glass-edge)]">
          <table className="w-full text-xs">
            <thead className="bg-[var(--color-surface-raised)] text-[var(--color-muted)]">
              <tr>
                <th className="px-3 py-2 text-start font-medium">{tr("audit_col_when")}</th>
                <th className="px-3 py-2 text-start font-medium">{tr("audit_col_what")}</th>
                <th className="px-3 py-2 text-start font-medium">{tr("audit_col_ps4")}</th>
                <th className="px-3 py-2 text-start font-medium">{tr("audit_col_who")}</th>
                <th className="px-3 py-2 text-end font-medium">{tr("audit_col_result")}</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[var(--color-border)]">
              {shown.map((e, i) => {
                const ok = e.status >= 200 && e.status < 400;
                return (
                  <tr key={`${e.atMs}-${i}`}>
                    <td className="whitespace-nowrap px-3 py-1.5 tabular-nums text-[var(--color-muted)]">
                      {formatDate(e.atMs, "stamp")}
                    </td>
                    <td className="px-3 py-1.5 font-mono" dir="ltr">
                      {e.method} {e.path}
                    </td>
                    <td className="px-3 py-1.5 font-mono" dir="ltr">
                      {e.addr ?? "—"}
                    </td>
                    <td className="px-3 py-1.5">{tr(VIA_KEYS[e.via] ?? "audit_via_app")}</td>
                    <td className={`px-3 py-1.5 text-end tabular-nums ${ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]"}`}>
                      {e.status} · {e.ms} ms
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
