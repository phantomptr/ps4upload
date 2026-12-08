import { useCallback, useEffect, useState } from "react";
import { Link } from "react-router";
import { CheckCircle2, Circle, HelpCircle, RefreshCw } from "lucide-react";
import { foregroundSlot, npState } from "../api/npSignin";
import { rpStatus } from "../api/remotePlay";
import { Button } from "./Button";
import { Card } from "./Card";
import { nextStep, setupSteps, type SetupInput, type SetupStep, type StepId } from "../lib/rpSetup";
import { useTr } from "../state/lang";

const KEY = "ps4upload.rpEnabledByHand";

/** "Remote Play is on in the PS4's settings", ticked by hand, kept per PS4 on this computer. */
function readTicked(addr: string): boolean {
  try {
    const all = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, unknown>;
    return all[addr] === true;
  } catch {
    return false;
  }
}

function writeTicked(addr: string, on: boolean): void {
  try {
    const all = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, unknown>;
    if (on) all[addr] = true;
    else delete all[addr];
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    /* private mode: the tick lasts this visit only */
  }
}

const LABEL: Record<StepId, string> = {
  helper: "rps_helper",
  user: "rps_user",
  activated: "rps_activated",
  signed_in: "rps_signed_in",
  rp_enabled: "rps_rp_enabled",
  paired: "rps_paired",
  play: "rps_play",
};

const HOW: Record<StepId, string> = {
  helper: "rps_helper_how",
  user: "rps_user_how",
  activated: "rps_activated_how",
  signed_in: "rps_signed_in_how",
  rp_enabled: "rps_rp_enabled_how",
  paired: "rps_paired_how",
  play: "rps_play_how",
};

/** Reads what it can from the PS4; every failure leaves that step "not known". */
function useSetup(addr: string): { steps: SetupStep[]; reload: () => void; tick: (on: boolean) => void; ticked: boolean } {
  const [input, setInput] = useState<Omit<SetupInput, "rpEnabledByHand">>({
    helperUp: null,
    foregroundSlot: null,
    activated: null,
    signedIn: null,
    paired: null,
  });
  const [ticked, setTicked] = useState(() => readTicked(addr));

  const reload = useCallback(() => {
    void (async () => {
      let helperUp: boolean | null = null;
      let slot: number | null = null;
      let activated: boolean | null = null;
      let signedIn: boolean | null = null;
      try {
        slot = await foregroundSlot(addr, { quiet: true });
        helperUp = true;
        if (slot > 0) {
          const s = await npState(addr, slot, { quiet: true });
          activated = s.activated;
          signedIn = s.signedIn;
        }
      } catch {
        if (slot === null) helperUp = false;
      }
      let paired: boolean | null;
      try {
        paired = (await rpStatus(addr, { quiet: true })).registered;
      } catch {
        paired = null;
      }
      setInput({ helperUp, foregroundSlot: slot, activated, signedIn, paired });
    })();
  }, [addr]);

  useEffect(() => {
    reload();
  }, [reload]);

  const tick = (on: boolean) => {
    writeTicked(addr, on);
    setTicked(on);
  };
  return { steps: setupSteps({ ...input, rpEnabledByHand: ticked }), reload, tick, ticked };
}

function StepIcon({ step }: { step: SetupStep }) {
  if (step.state === "done") return <CheckCircle2 className="h-4 w-4 shrink-0 text-[var(--color-good)]" aria-hidden />;
  if (step.state === "unknown") return <HelpCircle className="h-4 w-4 shrink-0 text-[var(--color-muted)]" aria-hidden />;
  return <Circle className="h-4 w-4 shrink-0 text-[var(--color-muted)]" aria-hidden />;
}

/** Remote Play › Set up: every step, each ticked from the PS4 where it can be read. */
export function RpSetupCard({ addr }: { addr: string }) {
  const tr = useTr();
  const { steps, reload, tick, ticked } = useSetup(addr);
  return (
    <Card
      title={tr("rps_title")}
      actions={
        <Button variant="ghost" onClick={reload}>
          <RefreshCw className="h-4 w-4" aria-hidden />
          {tr("np_check_again")}
        </Button>
      }
    >
      <ol className="flex flex-col gap-2 text-sm">
        {steps.map((s) => (
          <li key={s.id} className="flex items-start gap-2">
            <StepIcon step={s} />
            <div className="min-w-0 flex-1">
              <p className={s.state === "done" ? "" : "font-medium"}>
                {tr(LABEL[s.id])}
                {s.state === "unknown" && <span className="text-[var(--color-muted)]"> · {tr("rps_unknown")}</span>}
              </p>
              <p className="text-xs text-[var(--color-muted)]">{tr(HOW[s.id])}</p>
              {s.manual && (
                <label className="mt-1 flex items-center gap-2 text-xs">
                  <input type="checkbox" checked={ticked} onChange={(e) => tick(e.target.checked)} />
                  {tr("rps_tick")}
                </label>
              )}
              {s.to && s.state !== "done" && s.id !== "play" && (
                <Link to={s.to} className="text-xs font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
                  {tr("rps_open")}
                </Link>
              )}
            </div>
          </li>
        ))}
      </ol>
      <p className="mt-3 text-xs text-[var(--color-muted)]">{tr("rps_untested")}</p>
    </Card>
  );
}

/** Home: how far the Remote Play setup is, and the next step. */
export function RpSetupHomeCard({ addr }: { addr: string }) {
  const tr = useTr();
  const { steps } = useSetup(addr);
  const done = steps.filter((s) => s.state === "done" && s.id !== "play").length;
  const total = steps.length - 1;
  const next = nextStep(steps);
  return (
    <Card title={tr("rps_title")}>
      <div className="flex flex-col gap-2 text-sm">
        <p>{next ? tr("rps_progress", { done, total }) : tr("rps_ready")}</p>
        {next && <p className="text-[var(--color-muted)]">{tr("rps_next", { step: tr(LABEL[next.id]) })}</p>}
        <Link to="/play" className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline">
          {tr("rps_open_setup")}
        </Link>
      </div>
    </Card>
  );
}
