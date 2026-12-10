import { useSearchParams } from "react-router";
import { useEffect, useState } from "react";
import { CheckCircle2, Gauge, Info, Loader2, Network, Square, TriangleAlert, XCircle } from "lucide-react";
import {
  cancelSpeedTest,
  getNetDoctor,
  getTransferSettings,
  speedTestStatus,
  startSpeedTest,
  type NetDoctor,
  type SpeedTest,
} from "../api/engine";
import { Button } from "./Button";
import { Card } from "./Card";
import { ProgressBar } from "./ProgressBar";
import { errorText, explainReason, plainText } from "../lib/errorText";
import { formatSpeed } from "../lib/format";
import { logAction } from "../lib/appLog";
import { netAdvice, TEST_SIZES, testPercent, type FindingTone } from "../lib/netDoctor";
import { useTr } from "../state/lang";

const POLL_MS = 500;
const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm";

const TONE: Record<FindingTone, { Icon: typeof Info; color: string }> = {
  good: { Icon: CheckCircle2, color: "text-[var(--color-good)]" },
  warn: { Icon: TriangleAlert, color: "text-[var(--color-warn)]" },
  bad: { Icon: XCircle, color: "text-[var(--color-bad)]" },
  info: { Icon: Info, color: "text-[var(--color-muted)]" },
};

const PHASE_KEY: Record<SpeedTest["phase"], string> = {
  preparing: "net_phase_preparing",
  upload: "net_phase_upload",
  download: "net_phase_download",
  cleanup: "net_phase_cleanup",
  done: "net_phase_cleanup",
};

/** "Why is it slow?": this computer's link, the PS4's reply time and a real speed test, with plain
 *  advice. */
export function NetworkCard({ addr, ready }: { addr: string; ready: boolean }) {
  // Opened from a slow upload's "Why so slow?": brought into view.
  const [params] = useSearchParams();
  const focus = params.get("focus") === "network";
  useEffect(() => {
    if (!focus) return;
    const t = setTimeout(() => document.getElementById("network-card")?.scrollIntoView({ block: "start" }), 50);
    return () => clearTimeout(t);
  }, [focus]);
  const tr = useTr();
  const [doctor, setDoctor] = useState<NetDoctor | null>(null);
  const [test, setTest] = useState<SpeedTest | null>(null);
  const [checking, setChecking] = useState(false);
  const [size, setSize] = useState(128);
  const [limit, setLimit] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  // A running test is asked for again and again; hidden, the screen stops asking and goes on when
  // it is shown again.
  useEffect(() => {
    if (test?.state !== "running") return;
    let gone = false;
    const timer = setTimeout(() => {
      speedTestStatus(test.id, { quiet: true }).then(
        (t) => {
          if (!gone) setTest(t);
        },
        (e: unknown) => {
          if (gone) return;
          setTest(null);
          setError(errorText(tr, e));
        },
      );
    }, POLL_MS);
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  }, [test, tr]);

  const check = async () => {
    setChecking(true);
    setError(null);
    try {
      const [d, s] = await Promise.all([getNetDoctor(addr), getTransferSettings({ quiet: true }).catch(() => null)]);
      setDoctor(d);
      setLimit(s?.bandwidthCapMbps ?? null);
      logAction("network: check");
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setChecking(false);
    }
  };

  const runTest = async () => {
    setError(null);
    try {
      const t = await startSpeedTest(addr, size);
      logAction(`network: speed test ${size} MiB`);
      setTest(t);
      if (!doctor) void check();
    } catch (e) {
      setError(errorText(tr, e));
    }
  };

  const running = test?.state === "running";
  const findings = netAdvice(doctor, test, limit);

  return (
    <Card className="lg:col-span-2" title={tr("net_title")} icon={Network}>
      <div className="flex flex-col gap-3 text-sm">
        <p className="text-xs text-[var(--color-muted)]">{tr("net_intro")}</p>
        <div className="flex flex-wrap items-end gap-2">
          <Button onClick={() => void check()} disabled={checking}>
            {checking ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Network className="h-4 w-4" aria-hidden />}
            {tr("net_check")}
          </Button>
          <label className="flex flex-col gap-1">
            <span className="text-[var(--color-muted)]">{tr("net_test_size")}</span>
            <select className={fieldClass} value={size} disabled={running} onChange={(e) => setSize(Number(e.target.value))}>
              {TEST_SIZES.map((s) => (
                <option key={s} value={s}>
                  {s} MiB
                </option>
              ))}
            </select>
          </label>
          {running ? (
            <Button onClick={() => test && void cancelSpeedTest(test.id).catch(() => {})}>
              <Square className="h-4 w-4" aria-hidden />
              {tr("net_test_stop")}
            </Button>
          ) : (
            <Button variant="primary" onClick={() => void runTest()} disabled={!ready}>
              <Gauge className="h-4 w-4" aria-hidden />
              {tr("net_test_run")}
            </Button>
          )}
        </div>
        {!ready && <p className="text-xs text-[var(--color-muted)]">{tr("net_needs_helper")}</p>}

        {test && running && (
          <div className="flex flex-col gap-1">
            <ProgressBar label={tr("net_test_run")} value={testPercent(test)} tone="accent" />
            <p className="text-xs text-[var(--color-muted)]">{tr(PHASE_KEY[test.phase])}</p>
          </div>
        )}
        {test && test.state === "done" && (
          <p role="status" className="font-medium" dir="auto">
            {tr("net_result", {
              up: test.upBps !== undefined ? formatSpeed(test.upBps) : "?",
              down: test.downBps !== undefined ? formatSpeed(test.downBps) : "?",
            })}
          </p>
        )}
        {test && test.state === "failed" && (
          <p role="alert" className="text-[var(--color-bad)]">
            {tr("net_test_failed")} {plainText(tr, explainReason(test.reason, test.error ?? ""))}
          </p>
        )}
        {test && test.state === "cancelled" && <p className="text-[var(--color-muted)]">{tr("net_test_stopped")}</p>}

        {findings.length > 0 && (
          <ul className="flex flex-col gap-2">
            {findings.map((f) => {
              const { Icon, color } = TONE[f.tone];
              return (
                <li key={f.key} className="flex items-start gap-2">
                  <Icon className={`mt-0.5 h-4 w-4 shrink-0 ${color}`} aria-hidden />
                  <span>{tr(f.key, f.params)}</span>
                </li>
              );
            })}
          </ul>
        )}
        {doctor && (
          <p className="text-xs text-[var(--color-muted)]" dir="ltr">
            {[doctor.host.iface, doctor.host.mtu ? `MTU ${doctor.host.mtu}` : "", doctor.replyMs !== undefined ? `${doctor.replyMs} ms` : ""]
              .filter(Boolean)
              .join(" · ")}
          </p>
        )}
        {error && (
          <p role="alert" className="text-[var(--color-bad)]">
            {error}
          </p>
        )}
      </div>
    </Card>
  );
}
