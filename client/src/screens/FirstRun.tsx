import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Link, useNavigate } from "react-router";
import clsx from "clsx";
import { CheckCircle2, Plus, RefreshCw } from "lucide-react";
import { getConsoleStatus, type ConsoleStatus } from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader, StatusDot } from "../components/Card";
import { FindButton, FoundConsoles } from "../components/FoundConsoles";
import { PairButton } from "../components/PairingDialog";
import { checkConsoleAddress } from "../lib/consoleAddress";
import { errorText } from "../lib/errorText";
import { usePayloadsStore, type LoaderHost } from "../lib/payloads";
import { firstRunStep } from "../lib/firstRun";
import { faqLink } from "../lib/faq";
import { ConsoleAway } from "../components/ConsoleAway";
import { GoldhenAutoRun } from "../components/GoldhenAutoRun";
import { HelperSendButton, HelperSendStatus } from "../components/HelperSendStatus";
import { LoaderHostChoice } from "../components/LoaderHostChoice";
import { NexhenLine } from "../components/NexhenLine";
import { useConsolesStore } from "../state/consoles";
import { statusError } from "../lib/useConsoleStatus";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useAutoScan } from "../state/discover";
import { changeSetupAddress, endSetup, setUpPs4, useFirstRunSetup } from "../state/firstRunSetup";
import { useHelperSend } from "../state/helperSend";
import { useTr } from "../state/lang";
import { useLoaderChoice } from "../state/ps4Firmware";
import { useSelectedAddr } from "../state/selectedConsole";
import { useTvMode } from "../state/tvMode";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

type HelperState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "running"; version?: string }
  /** It answers, but has not let this device in yet. */
  | { kind: "pairing" }
  | { kind: "not_running" }
  /** Asking failed. */
  | { kind: "error"; text: string; /** The PS4 itself does not answer. */ away: boolean };

function helperFrom(s: ConsoleStatus): HelperState {
  if (!s.helperUp) return { kind: "not_running" };
  return s.paired === false ? { kind: "pairing" } : { kind: "running", version: s.helperVersion };
}

/**
 * Setting a PS4 up: it looks for PS4s on the network by itself, and one press adds one (or its
 * address is typed). A PS4 whose helper already runs is ready then: nothing is sent to it. For
 * any other two steps follow, both open at once: what runs on it, GoldHEN or nexHEN (the person
 * says so; the app cannot tell), and Send helper, which goes on by itself until the helper answers.
 * Can be run again at any time (Connection links to it); the app opens on it while no PS4 is added.
 */
export default function FirstRun() {
  const tr = useTr();
  // The PS4 being set up, while it is the one these screens are for (App.tsx keeps screens per PS4).
  const setup = useFirstRunSetup();
  const selected = useSelectedAddr();
  const addr = setup.addr === selected ? setup.addr : null;
  // What is known of its helper, with the PS4 it is about: a late answer about another says nothing.
  const [got, setGot] = useState<{ addr: string; state: HelperState } | null>(null);
  const setHelper = useCallback((about: string, state: HelperState) => {
    if (useFirstRunSetup.getState().addr === about) setGot({ addr: about, state });
  }, []);
  const helper: HelperState = addr === null ? { kind: "idle" } : got?.addr === addr ? got.state : { kind: "checking" };
  const helperPort = usePayloadsStore((s) => s.helperPortFor(addr ?? ""));
  const runs = usePayloadsStore((s) => s.said[addr ?? ""]?.runs);
  const sent = useHelperSend(addr ?? "");
  // Found with its helper running: the steps to start one stay away unless it says otherwise.
  const { expectHelper } = setup;
  useAutoScan(!useTvMode() && addr === null);
  // Leaving the screen stops nothing (the look for the helper ends by itself after a minute): it is
  // kept, and shows how it went when it is back.

  const answers = helper.kind === "running" || helper.kind === "pairing";
  const step = firstRunStep({ added: addr !== null, helperUp: answers });
  const checkFailed = helper.kind === "error";
  // Nothing about starting a helper where one runs, or is known to.
  const short = answers || (expectHelper && (helper.kind === "checking" || checkFailed));

  const check = useCallback(
    async (a: string) => {
      setHelper(a, { kind: "checking" });
      try {
        const s = await getConsoleStatus(a);
        if (!s.helperUp && useFirstRunSetup.getState().addr === a) useFirstRunSetup.setState({ expectHelper: false });
        setHelper(a, helperFrom(s));
      } catch (e) {
        setHelper(a, { kind: "error", text: errorText(tr, e), away: statusError(e).key === "console_no_answer" });
      }
    },
    [tr, setHelper],
  );

  // One just added is asked at once; coming back to this screen asks nothing again.
  const asked = useRef<string | null>(null);
  useEffect(() => {
    if (addr !== null && asked.current !== addr) void check(addr);
    asked.current = addr;
  }, [addr, check]);

  // Left when it is ready: the next visit is for another PS4.
  const ready = helper.kind === "running";
  useEffect(() => (ready && addr ? () => endSetup(addr) : undefined), [ready, addr]);

  // The shell sees it too: the helper came up, or let this device in, meanwhile.
  const { light } = useConsoleRuntime(addr);
  const settled = helper.kind !== "idle" && helper.kind !== "checking" && helper.kind !== "running";
  // The helper just sent answers.
  const came = sent?.kind === "up";
  useEffect(() => {
    if (addr && (light === "up" || came) && settled) void check(addr);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [light, came]);

  // It opened by itself with no PS4 (a browser that was never here), and the engine's PS4s came
  // after: there is nothing to set up.
  const navigate = useNavigate();
  const consoles = useConsolesStore((s) => s.consoles.length);
  const name = useConsolesStore((s) => s.consoles.find((c) => c.addr === addr)?.name);
  const [startedWithNone] = useState(consoles === 0);
  const adding = useRef(false);
  useEffect(() => {
    if (startedWithNone && consoles > 0 && !adding.current) void navigate("/home", { replace: true });
  }, [startedWithNone, consoles, navigate]);

  const onAdded = (a: string, name?: string, helperRunning = false) => {
    adding.current = true;
    setUpPs4(a, name, helperRunning);
  };

  const checkAgain = addr && (
    <div>
      <Button onClick={() => void check(addr)}>
        <RefreshCw className="h-4 w-4" aria-hidden />
        {tr("check_again")}
      </Button>
    </div>
  );

  return (
    <div className="app-page flex max-w-3xl flex-col gap-4">
      <PageHeader title={tr("firstrun_title")} description={tr("firstrun_intro")} />

      <Step n={1} title={tr("firstrun_add_title")} state={addr ? "done" : "current"}>
        {addr ? (
          <div className="flex flex-col gap-3">
            <p className="text-sm">
              {tr("firstrun_added")}{" "}
              <span className="font-mono" dir="ltr">
                {addr}
              </span>
            </p>
            {!answers && sent?.kind !== "busy" && (
              <div>
                <Button size="sm" variant="ghost" onClick={changeSetupAddress} data-testid="firstrun-change-address">
                  {tr("firstrun_change_addr")}
                </Button>
              </div>
            )}
            {helper.kind === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
            {checkFailed && (
              <>
                <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
                  {helper.text}
                </p>
                {checkAgain}
                {helper.away && addr && (
                  <ConsoleAway addr={addr} text={tr("console_away_hint")} onMoved={(to) => useFirstRunSetup.setState({ addr: to })} />
                )}
              </>
            )}
          </div>
        ) : (
          <AddPs4 key={setup.draft?.addr} draft={setup.draft} onAdded={onAdded} />
        )}
      </Step>

      {!short && (
        <>
          <Step n={2} title={tr("firstrun_loader_title")} state={step < 2 ? "later" : "current"}>
            <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("firstrun_jb_text")}</p>
            {addr && (
              <>
                <LoaderHostChoice addr={addr} disabled={sent?.kind === "busy"} />
                {/* Not said yet: how to tell the two apart. */}
                <RunsSteps addr={addr} runs={runs ?? "unsure"} />
              </>
            )}
          </Step>

          <Step n={3} title={tr("firstrun_send_title")} state={step < 2 ? "later" : "current"}>
            {addr && step >= 2 && (
              <div className="flex flex-col gap-3">
                <p className="text-sm text-[var(--color-muted)]">
                  {tr("firstrun_send_text", { send: tr("send_helper"), port: helperPort })}
                </p>
                <div>
                  <HelperSendButton addr={addr} name={name} how={`setup, ${runs ?? "not said"}`} showsLoaderHelp />
                </div>
                <HelperSendStatus addr={addr} name={name} loaderHelp />
              </div>
            )}
          </Step>
        </>
      )}

      <Step
        n={short ? 2 : 4}
        title={tr("firstrun_check_title")}
        state={helper.kind === "running" ? "done" : helper.kind === "pairing" ? "current" : "later"}
      >
        {addr && helper.kind === "pairing" && (
          <div className="flex flex-col items-start gap-3" data-testid="firstrun-pairing">
            <StatusDot tone="warn" label={tr("helper_running")} />
            <p className="text-sm">{tr("session_needs_pairing")}</p>
            <PairButton addr={addr} size="md" />
          </div>
        )}
        {helper.kind === "running" && (
          <div className="flex flex-col gap-3" data-testid="firstrun-ready">
            <StatusDot
              tone="good"
              label={helper.version ? tr("helper_running_version", { version: helper.version }) : tr("helper_running")}
            />
            <p className="text-sm">{tr("firstrun_ready")}</p>
            {/* What starts it at every boot: nexHEN's switch shows by itself where nexHEN is. */}
            {addr && runs !== "goldhen" && <NexhenLine addr={addr} ready />}
            {addr && runs === "goldhen" && <GoldhenAutoRun addr={addr} />}
            <div className="flex flex-wrap gap-2">
              <Link
                to="/home"
                className="inline-flex min-h-9 items-center rounded-[var(--radius-control)] bg-[image:var(--accent-fill)] px-4 text-sm font-medium text-[var(--color-accent-contrast)]"
              >
                {tr("firstrun_go_home")}
              </Link>
              <Link
                to="/send"
                className="inline-flex min-h-9 items-center rounded-[var(--radius-control)] bg-[var(--color-surface-3)] px-4 text-sm font-medium"
              >
                {tr("firstrun_go_upload")}
              </Link>
            </div>
          </div>
        )}
      </Step>
    </div>
  );
}

/** What to do on the PS4 before the helper is sent, for what runs there and its firmware. */
function RunsSteps({ addr, runs }: { addr: string; runs: LoaderHost | "unsure" }) {
  const tr = useTr();
  const { choice } = useLoaderChoice(addr);
  const send = tr("send_helper");
  const lines =
    runs === "nexhen"
      ? [tr("firstrun_nexhen", { send })]
      : runs === "unsure"
        ? [tr("firstrun_unsure_help")]
        : choice.kind === "none"
          ? [tr("loader_need_nexhen")]
          : [tr("goldhen_binloader"), tr("firstrun_goldhen_press", { send })];
  return (
    <div className="mt-3 flex flex-col gap-2 text-sm" data-testid="firstrun-runs">
      {lines.map((l) => (
        <p key={l} className="text-[var(--color-muted)]">
          {l}
        </p>
      ))}
      <Link to={faqLink("goldhen")} className="font-medium text-[var(--color-accent-bright)] underline">
        {tr("loader_closed_help")}
      </Link>
    </div>
  );
}

/** One numbered step: done (a tick), the one to do now, or one for later (dimmed). */
function Step({
  n,
  title,
  state,
  children,
}: {
  n: number;
  title: string;
  state: "done" | "current" | "later";
  children: ReactNode;
}) {
  const tr = useTr();
  return (
    <Card className={clsx(state === "later" && "opacity-60")}>
      <section aria-label={tr("firstrun_step", { n, title })} aria-current={state === "current" ? "step" : undefined}>
        <h2 className="mb-2 flex items-center gap-3 text-base font-semibold">
          <span
            className={clsx(
              "flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-sm",
              state === "done"
                ? "bg-[var(--color-good-soft)] text-[var(--color-good)]"
                : state === "current"
                  ? "bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]"
                  : "bg-[var(--color-surface-3)] text-[var(--color-muted)]",
            )}
            aria-hidden
          >
            {state === "done" ? <CheckCircle2 className="h-4 w-4" /> : n}
          </span>
          {title}
        </h2>
        {children}
      </section>
    </Card>
  );
}

/** Step 1: the PS4s found on the network, or the address typed. */
function AddPs4({
  draft,
  onAdded,
}: {
  /** An address to correct. */
  draft: { addr: string; name: string } | null;
  onAdded: (addr: string, name?: string, helperRunning?: boolean) => void;
}) {
  const tr = useTr();
  const [addr, setAddr] = useState(draft?.addr ?? "");
  const [name, setName] = useState(draft?.name ?? "");
  const [error, setError] = useState<string | null>(null);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const c = checkConsoleAddress(addr);
    if (!c.ok) {
      setError(c.reason === "empty" ? tr("addr_empty") : tr("addr_invalid"));
      return;
    }
    onAdded(c.addr, name);
  };

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-3">
        <div>
          <FindButton />
        </div>
        <FoundConsoles onAdd={(f) => onAdded(f.addr, f.name, f.helperRunning)} />
      </div>
      <p className="text-sm text-[var(--color-muted)]">{tr("firstrun_add_text", { find: tr("find_consoles") })}</p>
      <form onSubmit={submit} className="flex flex-col gap-3 sm:flex-row sm:items-end" noValidate>
        <label className="flex flex-1 flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("console_ip")}</span>
          <input
            className={fieldClass}
            value={addr}
            onChange={(e) => setAddr(e.target.value)}
            placeholder="192.168.1.50"
            inputMode="url"
            autoComplete="off"
            autoCapitalize="off"
            spellCheck={false}
            aria-invalid={error ? true : undefined}
            dir="ltr"
          />
        </label>
        <label className="flex flex-1 flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("console_name_optional")}</span>
          <input className={fieldClass} value={name} onChange={(e) => setName(e.target.value)} maxLength={40} />
        </label>
        <Button type="submit">
          <Plus className="h-4 w-4" aria-hidden />
          {tr("add")}
        </Button>
      </form>
      {error && (
        <p role="alert" className="text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
    </div>
  );
}
