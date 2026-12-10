import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Link } from "react-router";
import clsx from "clsx";
import { CheckCircle2, Loader2, Plus, RefreshCw, Search, Send } from "lucide-react";
import { discoverConsoles, EngineError, getConsoleStatus, sendHelper, type FoundConsole } from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader, StatusDot } from "../components/Card";
import { logAction } from "../lib/appLog";
import { checkConsoleAddress } from "../lib/consoleAddress";
import { errorText, withDetails } from "../lib/errorText";
import { ELF_LOADER_PORT, GOLDHEN_PORT, usePayloadsStore } from "../lib/payloads";
import { firstRunStep, type FirstRunProgress } from "../lib/firstRun";
import { rememberHostIds } from "../lib/movedConsole";
import { track } from "../state/activity";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** How often and how long the wizard asks whether the helper answers after a send. */
const POLL_MS = 3000;
const POLL_TRIES = 20;

type HelperState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "running"; version?: string; paired?: boolean }
  | { kind: "not_running" }
  | { kind: "sending" }
  | { kind: "waiting" }
  | { kind: "no_answer" }
  | { kind: "error"; text: string };

/**
 * Setting a PS4 up, one step after another: the jailbreak and GoldHEN (the person says so; the app
 * cannot tell), the loader port, adding the PS4, sending the helper once, and checking that it
 * answers. Each step opens once the one before is done. Can be run again at any time (Connection
 * links to it); the app opens on it while no PS4 is added.
 */
export default function FirstRun() {
  const tr = useTr();
  const add = useConsolesStore((s) => s.add);
  const [jailbroken, setJailbroken] = useState(false);
  const [port, setPort] = useState<number>(ELF_LOADER_PORT);
  const [addr, setAddr] = useState<string | null>(null);
  const [helper, setHelper] = useState<HelperState>({ kind: "idle" });
  const live = useRef(true);
  const pollTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    live.current = true;
    return () => {
      live.current = false;
      if (pollTimer.current) clearTimeout(pollTimer.current);
    };
  }, []);

  const progress: FirstRunProgress = {
    jailbroken,
    added: addr !== null,
    helperUp: helper.kind === "running",
  };
  const step = firstRunStep(progress);

  const check = useCallback(
    async (a: string) => {
      setHelper({ kind: "checking" });
      try {
        const s = await getConsoleStatus(a);
        if (!live.current) return;
        setHelper(s.helperUp ? { kind: "running", version: s.helperVersion, paired: s.paired } : { kind: "not_running" });
      } catch (e) {
        if (live.current) setHelper({ kind: "error", text: errorText(tr, e) });
      }
    },
    [tr],
  );

  const onAdded = (a: string, name?: string) => {
    add(a, name);
    // The loader port goes with the PS4: Payloads and every later helper send use it.
    usePayloadsStore.getState().setPort(a, port);
    setAddr(a);
    void check(a);
  };

  /** After a send: ask every few seconds until the helper answers, for about a minute. */
  const poll = (a: string, left: number) => {
    pollTimer.current = setTimeout(async () => {
      try {
        const s = await getConsoleStatus(a);
        if (!live.current) return;
        if (s.helperUp) {
          setHelper({ kind: "running", version: s.helperVersion, paired: s.paired });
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
    try {
      await track("helper", addr, { addr }, () => sendHelper(addr, undefined, port));
      logAction(`send helper (setup, port ${port})`);
      if (!live.current) return;
      setHelper({ kind: "waiting" });
      poll(addr, POLL_TRIES);
    } catch (e) {
      if (!live.current) return;
      setHelper({
        kind: "error",
        text: e instanceof EngineError && e.kind === "unreachable" ? errorText(tr, e) : withDetails(tr, "send_failed", e),
      });
    }
  };

  return (
    <div className="app-page flex max-w-3xl flex-col gap-4">
      <PageHeader title={tr("firstrun_title")} description={tr("firstrun_intro")} />

      <Step n={1} title={tr("firstrun_jb_title")} state={step > 1 ? "done" : "current"}>
        <p className="text-sm text-[var(--color-muted)]">{tr("firstrun_jb_text")}</p>
        <label className="mt-3 flex items-start gap-3 text-sm">
          <input
            type="checkbox"
            className="mt-0.5 h-4 w-4 accent-[var(--color-accent)]"
            checked={jailbroken}
            onChange={(e) => setJailbroken(e.target.checked)}
          />
          <span>{tr("firstrun_jb_confirm")}</span>
        </label>
      </Step>

      <Step n={2} title={tr("firstrun_loader_title")} state={step < 2 ? "later" : addr ? "done" : "current"}>
        <p className="text-sm text-[var(--color-muted)]">
          {tr(port === ELF_LOADER_PORT ? "guide_step_loader" : "firstrun_loader_text")}
        </p>
        <fieldset className="mt-3 flex flex-col gap-2 text-sm" disabled={step < 2 || addr !== null}>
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

      <Step n={3} title={tr("firstrun_add_title")} state={step < 3 ? "later" : addr ? "done" : "current"}>
        {addr ? (
          <p className="text-sm">
            {tr("firstrun_added")}{" "}
            <span className="font-mono" dir="ltr">
              {addr}
            </span>
          </p>
        ) : (
          step >= 3 && <AddPs4 onAdded={onAdded} />
        )}
      </Step>

      <Step n={4} title={tr("firstrun_send_title")} state={step < 4 ? "later" : helper.kind === "running" ? "done" : "current"}>
        {step >= 4 && addr && (
          <div className="flex flex-col gap-3">
            {helper.kind === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
            {helper.kind === "running" && <p className="text-sm">{tr("firstrun_helper_up")}</p>}
            {(helper.kind === "not_running" || helper.kind === "error" || helper.kind === "sending") && (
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
                <div>
                  <Button onClick={() => void check(addr)}>
                    <RefreshCw className="h-4 w-4" aria-hidden />
                    {tr("check_again")}
                  </Button>
                </div>
              </div>
            )}
            {helper.kind === "error" && (
              <p role="alert" className="text-sm text-[var(--color-bad)]">
                {helper.text}
              </p>
            )}
          </div>
        )}
      </Step>

      <Step n={5} title={tr("firstrun_check_title")} state={helper.kind === "running" ? "done" : "later"}>
        {helper.kind === "running" && (
          <div className="flex flex-col gap-3" data-testid="firstrun-ready">
            <StatusDot
              tone={helper.paired === false ? "warn" : "good"}
              label={
                helper.version
                  ? tr("helper_running_version", { version: helper.version })
                  : tr("helper_running")
              }
            />
            <p className="text-sm">{tr(helper.paired === false ? "firstrun_needs_pairing" : "firstrun_ready")}</p>
            <div className="flex flex-wrap gap-2">
              <Link
                to={helper.paired === false ? "/connection" : "/home"}
                className="inline-flex min-h-9 items-center rounded-[var(--radius-control)] bg-[image:var(--accent-fill)] px-4 text-sm font-medium text-[var(--color-accent-contrast)]"
              >
                {tr(helper.paired === false ? "open_connection" : "firstrun_go_home")}
              </Link>
              <Link
                to="/transfers"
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

/** Step 3: the PS4's address typed, or picked from the ones found on the network. */
function AddPs4({ onAdded }: { onAdded: (addr: string, name?: string) => void }) {
  const tr = useTr();
  const [addr, setAddr] = useState("");
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [finding, setFinding] = useState(false);
  const [found, setFound] = useState<FoundConsole[] | null>(null);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const c = checkConsoleAddress(addr);
    if (!c.ok) {
      setError(c.reason === "empty" ? tr("addr_empty") : tr("addr_invalid"));
      return;
    }
    onAdded(c.addr, name);
  };

  const find = async () => {
    setFinding(true);
    setError(null);
    try {
      const found = await discoverConsoles();
      // Which ID each saved PS4 has, so a later move to another address is recognised.
      rememberHostIds(found, useConsolesStore.getState().consoles.map((c) => c.addr));
      setFound(found);
    } catch (e) {
      setFound(null);
      setError(errorText(tr, e));
    } finally {
      setFinding(false);
    }
  };

  return (
    <div className="flex flex-col gap-3">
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
        <Button type="submit" variant="primary">
          <Plus className="h-4 w-4" aria-hidden />
          {tr("add")}
        </Button>
      </form>
      <div>
        <Button onClick={() => void find()} disabled={finding}>
          {finding ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <Search className="h-4 w-4" aria-hidden />}
          {finding ? tr("finding") : tr("find_consoles")}
        </Button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
      {found && found.length === 0 && <p className="text-sm">{tr("found_none")}</p>}
      {found && found.length > 0 && (
        <ul className="flex flex-col gap-2">
          {found.map((f) => (
            <li
              key={f.addr}
              className="flex items-center justify-between gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface)] px-3 py-2"
            >
              <span className="min-w-0 truncate text-sm">
                {f.name ? `${f.name} · ` : ""}
                <span className="font-mono" dir="ltr">
                  {f.addr}
                </span>
              </span>
              <Button variant="ghost" onClick={() => onAdded(f.addr, f.name)}>
                {tr("add")}
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
