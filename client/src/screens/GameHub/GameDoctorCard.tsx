/**
 * "Something wrong?": one button that checks the usual reasons a game does not show on the PS4's
 * home screen or does not start, and says which one failed. Nothing on the PS4 is changed.
 */
import { useState } from "react";
import { AlertTriangle, CheckCircle2, HelpCircle, RefreshCw, Stethoscope } from "lucide-react";
import type { CollectionTitle } from "../../api/collection";
import { getVolumes, listGames, scanGamesHealth } from "../../api/engine";
import { Button, Card } from "../../components";
import { errorText } from "../../lib/errorText";
import { doctorChecks, firstProblem, type DoctorCheck } from "../../lib/gameDoctor";
import { useConsoleRuntime } from "../../state/consoleStatus";
import { useTr } from "../../state/lang";
import { CardTitle } from "./CardTitle";

const NAMES: Record<DoctorCheck["id"], string> = {
  database: "missing_title",
  files: "gamecheck_title",
  firmware: "collection.console_firmware",
  free_space: "home_low_space_title",
};

function StatusIcon({ status }: { status: DoctorCheck["status"] }) {
  if (status === "pass") return <CheckCircle2 size={15} className="mt-0.5 shrink-0 text-[var(--color-good)]" aria-hidden />;
  if (status === "problem") return <AlertTriangle size={15} className="mt-0.5 shrink-0 text-[var(--color-bad)]" aria-hidden />;
  return <HelpCircle size={15} className="mt-0.5 shrink-0 text-[var(--color-muted)]" aria-hidden />;
}

export function GameDoctorCard({ addr, title }: { addr: string; title: CollectionTitle }) {
  const tr = useTr();
  const firmware = useConsoleRuntime(addr).status?.firmware;
  const [checks, setChecks] = useState<DoctorCheck[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      const [games, findings, volumes] = await Promise.allSettled([listGames(addr, true), scanGamesHealth(addr), getVolumes(addr)]);
      // Nothing answered: the PS4 or its helper is down, which is no diagnosis.
      if (games.status === "rejected" && findings.status === "rejected" && volumes.status === "rejected") throw games.reason;
      setChecks(
        doctorChecks({
          titleId: title.titleId,
          listed: games.status === "fulfilled" ? new Set(games.value.map((g) => g.titleId)) : null,
          findings: findings.status === "fulfilled" ? findings.value : null,
          volumes: volumes.status === "fulfilled" ? volumes.value : null,
          firmware,
          title,
        }),
      );
    } catch (e) {
      setChecks(null);
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const first = checks ? firstProblem(checks) : undefined;
  return (
    <Card>
      <CardTitle icon={Stethoscope}>{tr("doctor_title")}</CardTitle>
      <p className="mb-3 mt-2 text-xs text-[var(--color-muted)]">{tr("doctor_intro")}</p>
      {checks && (
        <div data-testid="game-doctor-result">
          <p className="mb-2 text-sm font-medium" role="status">
            {tr(first ? NAMES[first.id] : "gamecheck_none")}
          </p>
          <ul className="mb-3 grid gap-2">
            {checks.map((c) => (
              <li key={c.id} className="flex gap-2 rounded-md border border-[var(--color-border)] px-3 py-2" data-testid={`doctor-${c.id}`} data-status={c.status}>
                <StatusIcon status={c.status} />
                <div className="min-w-0 flex-1">
                  {c.status === "problem" && <p className="text-sm font-medium">{tr(NAMES[c.id])}</p>}
                  <p className="text-xs text-[var(--color-muted)]">{tr(c.key, c.params)}</p>
                </div>
              </li>
            ))}
          </ul>
        </div>
      )}
      {error && (
        <p className="error-text mb-3 text-xs text-[var(--color-bad)]" role="alert">
          {error}
        </p>
      )}
      <Button
        size="sm"
        variant={checks ? "ghost" : "secondary"}
        leftIcon={checks ? <RefreshCw size={13} aria-hidden /> : <Stethoscope size={13} aria-hidden />}
        loading={busy}
        disabled={busy}
        onClick={() => void run()}
        data-testid="game-doctor-run"
      >
        {tr(checks ? "copycheck.again" : "doctor_run")}
      </Button>
    </Card>
  );
}
