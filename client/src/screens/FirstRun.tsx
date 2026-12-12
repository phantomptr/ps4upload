import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Link, useNavigate } from "react-router";
import clsx from "clsx";
import { CheckCircle2, Loader2, Plus, RefreshCw, Send } from "lucide-react";
import { getConsoleStatus, type ConsoleStatus } from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader, StatusDot } from "../components/Card";
import { FindButton, FoundConsoles } from "../components/FoundConsoles";
import { PairButton } from "../components/PairingDialog";
import { checkConsoleAddress } from "../lib/consoleAddress";
import { errorText, helperSendError } from "../lib/errorText";
import { ELF_LOADER_PORT, GOLDHEN_PORT, usePayloadsStore } from "../lib/payloads";
import { firstRunStep } from "../lib/firstRun";
import { faqLink } from "../lib/faq";
import { showLoaderHelp } from "../lib/loaderStart";
import { LoaderClosedCard } from "../components/LoaderClosedCard";
import { useConsolesStore } from "../state/consoles";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useAutoScan } from "../state/discover";
import { sendHelperTo } from "../state/helperSend";
import { useTr } from "../state/lang";
import { useTvMode } from "../state/tvMode";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** How often and how long the wizard asks whether the helper answers after a send. */
const POLL_MS = 3000;
const POLL_TRIES = 20;

type HelperState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "running"; version?: string }
  /** It answers, but has not let this device in yet. */
  | { kind: "pairing" }
  | { kind: "not_running" }
  | { kind: "sending" }
  | { kind: "waiting" }
  | { kind: "no_answer" }
  /** Asking failed (`check`), or sending did. */
  | { kind: "error"; from: "check" | "send"; text: string }
  /** The send found nothing on port 9021: how to start the ELF loader. */
  | { kind: "loader_closed" };

function helperFrom(s: ConsoleStatus): HelperState {
  if (!s.helperUp) return { kind: "not_running" };
  return s.paired === false ? { kind: "pairing" } : { kind: "running", version: s.helperVersion };
}

/**
 * Setting a PS4 up: it looks for PS4s on the network by itself, and one press adds one (or its
 * address is typed). A PS4 whose helper already runs is ready then: nothing is sent to it. For
 * any other, the steps follow: the jailbreak and GoldHEN (the person says so; the app cannot
 * tell), the loader port, sending the helper once, and checking that it answers. Can be run
 * again at any time (Connection links to it); the app opens on it while no PS4 is added.
 */
export default function FirstRun() {
  const tr = useTr();
  const add = useConsolesStore((s) => s.add);
  const [jailbroken, setJailbroken] = useState(false);
  const [port, setPort] = useState<number>(ELF_LOADER_PORT);
  const [addr, setAddr] = useState<string | null>(null);
  const [helper, setHelper] = useState<HelperState>({ kind: "idle" });
  // Found with its helper running: the steps to start one stay away unless it says otherwise.
  const [expectHelper, setExpectHelper] = useState(false);
  const live = useRef(true);
  const pollTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useAutoScan(!useTvMode() && addr === null);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
      if (pollTimer.current) clearTimeout(pollTimer.current);
    };
  }, []);

  const answers = helper.kind === "running" || helper.kind === "pairing";
  const step = firstRunStep({ added: addr !== null, helperUp: answers, jailbroken });
  const checkFailed = helper.kind === "error" && helper.from === "check";
  // Nothing about starting a helper where one runs, or is known to.
  const short = answers || (expectHelper && (helper.kind === "checking" || checkFailed));

  const check = useCallback(
    async (a: string) => {
      setHelper({ kind: "checking" });
      try {
        const s = await getConsoleStatus(a);
        if (!live.current) return;
        if (!s.helperUp) setExpectHelper(false);
        setHelper(helperFrom(s));
      } catch (e) {
        if (live.current) setHelper({ kind: "error", from: "check", text: errorText(tr, e) });
      }
    },
    [tr],
  );

  // The shell sees it too: the helper came up, or let this device in, meanwhile.
  const { light } = useConsoleRuntime(addr);
  const settled = helper.kind !== "idle" && helper.kind !== "checking" && helper.kind !== "sending" && helper.kind !== "running";
  useEffect(() => {
    if (addr && light === "up" && settled) void check(addr);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [light]);

  // It opened by itself with no PS4 (a browser that was never here), and the engine's PS4s came
  // after: there is nothing to set up.
  const navigate = useNavigate();
  const consoles = useConsolesStore((s) => s.consoles.length);
  const [startedWithNone] = useState(consoles === 0);
  const adding = useRef(false);
  useEffect(() => {
    if (startedWithNone && consoles > 0 && !adding.current) void navigate("/home", { replace: true });
  }, [startedWithNone, consoles, navigate]);

  const onAdded = (a: string, name?: string, helperRunning = false) => {
    adding.current = true;
    add(a, name);
    setAddr(a);
    setExpectHelper(helperRunning);
    void check(a);
  };

  /** After a send: ask every few seconds until the helper answers, for about a minute. */
  const poll = (a: string, left: number) => {
    pollTimer.current = setTimeout(async () => {
      try {
        const s = await getConsoleStatus(a);
        if (!live.current) return;
        if (s.helperUp) {
          setHelper(helperFrom(s));
          return;
        }
      } catch {
        // Not up yet: the PS4 is busy starting it.
      }
      if (!live.current) return;
      if (left > 1) poll(a, left - 1);
      else setHelper({ kind: "no_answer" });
    }, POLL_MS);
  };

  const send = async () => {
    if (!addr) return;
    setHelper({ kind: "sending" });
    // The loader port goes with the PS4: Payloads and every later helper send use it.
    usePayloadsStore.getState().setPort(addr, port);
    try {
      const sent = await sendHelperTo(addr, undefined, { port, how: `setup, port ${port}` });
      if (!live.current) return;
      if (!sent) {
        void check(addr);
        return;
      }
      setHelper({ kind: "waiting" });
      poll(addr, POLL_TRIES);
    } catch (e) {
      if (!live.current) return;
      if (showLoaderHelp(e, port)) setHelper({ kind: "loader_closed" });
      else setHelper({ kind: "error", from: "send", text: helperSendError(tr, e) });
    }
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
            {helper.kind === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
            {checkFailed && (
              <>
                <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
                  {helper.text}
                </p>
                {checkAgain}
              </>
            )}
          </div>
        ) : (
          <AddPs4 onAdded={onAdded} />
        )}
      </Step>

      {!short && (
        <>
          <Step n={2} title={tr("firstrun_jb_title")} state={step < 2 ? "later" : step === 2 ? "current" : "done"}>
            <p className="text-sm text-[var(--color-muted)]">{tr("firstrun_jb_text")}</p>
            {step >= 2 && (
              <label className="mt-3 flex items-start gap-3 text-sm">
                <input
                  type="checkbox"
                  className="mt-0.5 h-4 w-4 accent-[var(--color-accent)]"
                  checked={jailbroken}
                  onChange={(e) => setJailbroken(e.target.checked)}
                />
                <span>{tr("firstrun_jb_confirm")}</span>
              </label>
            )}
          </Step>

          <Step n={3} title={tr("firstrun_loader_title")} state={step < 4 ? "later" : "current"}>
            <p className="text-sm text-[var(--color-muted)]">
              {tr(port === ELF_LOADER_PORT ? "guide_step_loader" : "firstrun_loader_text")}
            </p>
            {port === ELF_LOADER_PORT && (
              <p className="mt-2 text-sm text-[var(--color-muted)]" data-testid="firstrun-loader-goldhen">
                {tr("firstrun_loader_goldhen")}{" "}
                <Link to={faqLink("loader")} className="font-medium text-[var(--color-accent-bright)] underline">
                  {tr("loader_closed_help")}
                </Link>
              </p>
            )}
            <fieldset
              className="mt-3 flex flex-col gap-2 text-sm"
              disabled={step < 4 || helper.kind === "sending" || helper.kind === "waiting"}
            >
              <legend className="sr-only">{tr("firstrun_loader_title")}</legend>
              {[ELF_LOADER_PORT, GOLDHEN_PORT].map((p) => (
                <label key={p} className="flex items-center gap-3">
                  <input
                    type="radio"
                    name="loader-port"
                    className="h-4 w-4 accent-[var(--color-accent)]"
                    checked={port === p}
                    onChange={() => setPort(p)}
                  />
                  <span>{tr(p === ELF_LOADER_PORT ? "payloads_port_9021" : "payloads_port_9090")}</span>
                </label>
              ))}
            </fieldset>
          </Step>

          <Step n={4} title={tr("firstrun_send_title")} state={step < 4 ? "later" : "current"}>
            {step >= 4 && (
              <div className="flex flex-col gap-3">
                {(helper.kind === "not_running" || helper.kind === "error" || helper.kind === "sending" || helper.kind === "loader_closed") && (
                  <>
                    <p className="text-sm text-[var(--color-muted)]">
                      {tr("firstrun_send_text", { send: tr("send_helper"), port })}
                    </p>
                    <div>
                      <Button variant="primary" onClick={() => void send()} disabled={helper.kind === "sending"}>
                        {helper.kind === "sending" ? (
                          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
                        ) : (
                          <Send className="h-4 w-4" aria-hidden />
                        )}
                        {helper.kind === "sending" ? tr("sending_helper") : tr("send_helper")}
                      </Button>
                    </div>
                  </>
                )}
                {helper.kind === "waiting" && (
                  <p role="status" className="flex items-center gap-2 text-sm">
                    <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
                    {tr("firstrun_waiting")}
                  </p>
                )}
                {helper.kind === "no_answer" && (
                  <div className="flex flex-col gap-2">
                    <p role="alert" className="text-sm text-[var(--color-warn)]">
                      {tr("firstrun_no_answer")}
                    </p>
                    {checkAgain}
                  </div>
                )}
                {helper.kind === "loader_closed" && addr && (
                  <LoaderClosedCard
                    addr={addr}
                    onSent={() => {
                      setHelper({ kind: "waiting" });
                      poll(addr, POLL_TRIES);
                    }}
                  />
                )}
                {helper.kind === "error" && helper.from === "send" && (
                  <p role="alert" className="error-text text-sm text-[var(--color-bad)]">
                    {helper.text}
                  </p>
                )}
              </div>
            )}
          </Step>
        </>
      )}

      <Step
        n={short ? 2 : 5}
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
function AddPs4({ onAdded }: { onAdded: (addr: string, name?: string, helperRunning?: boolean) => void }) {
  const tr = useTr();
  const [addr, setAddr] = useState("");
  const [name, setName] = useState("");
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
