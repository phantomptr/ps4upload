import { useCallback, useEffect, useState, type FormEvent } from "react";
import clsx from "clsx";
import { KeyRound, Loader2, Plus, RefreshCw, Search, Send, Trash2 } from "lucide-react";
import {
  discoverConsoles,
  EngineError,
  engineErrorKey,
  getConsoleStatus,
  pairConsole,
  sendHelper,
  type ConsoleStatus,
  type FoundConsole,
} from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader, StatusDot } from "../components/Card";
import { logAction } from "../lib/appLog";
import { checkConsoleAddress } from "../lib/consoleAddress";
import { errorText } from "../lib/errorText";
import { compareVersions } from "../lib/version";
import { useEngineVersion } from "../lib/useEngineVersion";
import { useConsolesStore, type SavedConsole } from "../state/consoles";
import { useTr } from "../state/lang";

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

export default function Connection() {
  const tr = useTr();
  const engine = useEngineVersion();
  const consoles = useConsolesStore((s) => s.consoles);
  const add = useConsolesStore((s) => s.add);

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_connection")} description={tr("connection_intro")} />

      <Card title={tr("engine_title")}>
        {engine.state === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
        {engine.state === "up" && (
          <StatusDot
            tone="good"
            label={
              engine.version
                ? tr("engine_running_version", { version: engine.version })
                : tr("engine_running")
            }
          />
        )}
        {engine.state === "down" && (
          <div className="flex flex-col gap-1">
            <StatusDot tone="bad" label={tr("engine_down")} />
            <p className="text-sm text-[var(--color-muted)]">{tr("engine_down_hint")}</p>
          </div>
        )}
      </Card>

      <AddConsole onAdd={add} />

      <FindConsoles onAdd={add} saved={consoles} />

      <section className="flex flex-col gap-3" aria-label={tr("saved_consoles")}>
        <h2 className="text-base font-semibold">{tr("saved_consoles")}</h2>
        {consoles.length === 0 ? (
          <p className="text-sm text-[var(--color-muted)]">{tr("no_consoles")}</p>
        ) : (
          consoles.map((c) => (
            <ConsoleCard
              key={c.addr}
              console={c}
              engineVersion={engine.state === "up" ? engine.version : undefined}
            />
          ))
        )}
      </section>
    </div>
  );
}

function AddConsole({ onAdd }: { onAdd: (addr: string, name?: string) => void }) {
  const tr = useTr();
  const [addr, setAddr] = useState("");
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const check = checkConsoleAddress(addr);
    if (!check.ok) {
      setError(check.reason === "empty" ? tr("addr_empty") : tr("addr_invalid"));
      return;
    }
    onAdd(check.addr, name);
    setAddr("");
    setName("");
    setError(null);
  };

  return (
    <Card title={tr("add_console")}>
      <form onSubmit={submit} className="flex flex-col gap-3 sm:flex-row sm:items-start" noValidate>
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
            aria-describedby={error ? "add-console-error" : undefined}
            dir="ltr"
          />
        </label>
        <label className="flex flex-1 flex-col gap-1 text-sm">
          <span className="text-[var(--color-muted)]">{tr("console_name_optional")}</span>
          <input
            className={fieldClass}
            value={name}
            onChange={(e) => setName(e.target.value)}
            maxLength={40}
          />
        </label>
        <Button type="submit" variant="primary" className="sm:mt-6">
          <Plus className="h-4 w-4" aria-hidden />
          {tr("add")}
        </Button>
      </form>
      {error && (
        <p id="add-console-error" role="alert" className="mt-2 text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
    </Card>
  );
}

function FindConsoles({
  onAdd,
  saved,
}: {
  onAdd: (addr: string, name?: string) => void;
  saved: SavedConsole[];
}) {
  const tr = useTr();
  const [busy, setBusy] = useState(false);
  const [found, setFound] = useState<FoundConsole[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const find = async () => {
    setBusy(true);
    setError(null);
    try {
      setFound(await discoverConsoles());
    } catch (e) {
      setFound(null);
      setError(tr(engineErrorKey(e)));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Card
      title={tr("find_consoles")}
      actions={
        <Button onClick={find} disabled={busy}>
          {busy ? (
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          ) : (
            <Search className="h-4 w-4" aria-hidden />
          )}
          {busy ? tr("finding") : tr("find_consoles")}
        </Button>
      }
    >
      <p className="text-sm text-[var(--color-muted)]">{tr("find_consoles_hint")}</p>
      {error && <p className="mt-2 text-sm text-[var(--color-bad)]">{error}</p>}
      {found && found.length === 0 && (
        <p className="mt-2 text-sm">{tr("found_none")}</p>
      )}
      {found && found.length > 0 && (
        <ul className="mt-3 flex flex-col gap-2">
          {found.map((f) => {
            const already = saved.some((s) => s.addr === f.addr);
            return (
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
                <Button
                  variant="ghost"
                  disabled={already}
                  onClick={() => onAdd(f.addr, f.name)}
                >
                  {already ? tr("added") : tr("add")}
                </Button>
              </li>
            );
          })}
        </ul>
      )}
    </Card>
  );
}

type StatusState =
  | { state: "checking" }
  | { state: "done"; status: ConsoleStatus }
  | { state: "error"; messageKey: string };

function ConsoleCard({
  console: c,
  engineVersion,
}: {
  console: SavedConsole;
  /** The helper should be this version (engine and helper ship together). */
  engineVersion?: string;
}) {
  const tr = useTr();
  const selected = useConsolesStore((s) => s.selected === c.addr);
  const select = useConsolesStore((s) => s.select);
  const remove = useConsolesStore((s) => s.remove);
  const [status, setStatus] = useState<StatusState>({ state: "checking" });
  const [sending, setSending] = useState(false);
  const [sendResult, setSendResult] = useState<{ ok: boolean; text: string } | null>(null);

  const refresh = useCallback(async () => {
    setStatus({ state: "checking" });
    try {
      setStatus({ state: "done", status: await getConsoleStatus(c.addr) });
    } catch (e) {
      // The engine answered but could not reach the PS4: say so about the PS4.
      setStatus({
        state: "error",
        messageKey:
          e instanceof EngineError && e.kind === "http" ? "console_no_answer" : engineErrorKey(e),
      });
    }
  }, [c.addr]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const send = async () => {
    setSending(true);
    setSendResult(null);
    try {
      await sendHelper(c.addr);
      logAction("send helper");
      setSendResult({ ok: true, text: tr("helper_sent") });
      // The helper needs a few seconds to start before it answers.
      setTimeout(() => void refresh(), 5000);
    } catch (e) {
      // The loader's or the engine's own words, after ours.
      const detail = e instanceof EngineError && e.kind === "http" ? e.message : "";
      const key =
        e instanceof EngineError && e.kind === "unreachable" ? engineErrorKey(e) : "send_failed";
      setSendResult({ ok: false, text: detail ? `${tr(key)} (${detail})` : tr(key) });
    } finally {
      setSending(false);
    }
  };

  const helperUp = status.state === "done" && status.status.helperUp;
  const needsPairing = helperUp && status.state === "done" && status.status.paired === false;
  const helperVersion = status.state === "done" ? status.status.helperVersion : undefined;
  const helperOld =
    helperUp &&
    !!helperVersion &&
    !!engineVersion &&
    (compareVersions(helperVersion, engineVersion) ?? 0) < 0;
  const details =
    status.state === "done"
      ? [
          status.status.model,
          status.status.firmware ? tr("firmware_version", { version: status.status.firmware }) : "",
        ]
          .filter(Boolean)
          .join(" · ")
      : "";

  return (
    <Card
      className={clsx(selected && "ring-1 ring-[var(--color-accent)]")}
      title={
        <span className="flex flex-wrap items-baseline gap-2">
          <span>{c.name || tr("ps4_default_name")}</span>
          <span className="font-mono text-sm font-normal text-[var(--color-muted)]" dir="ltr">
            {c.addr}
          </span>
        </span>
      }
      actions={
        <>
          {!selected && (
            <Button variant="ghost" onClick={() => select(c.addr)}>
              {tr("use_this_console")}
            </Button>
          )}
          <Button
            variant="ghost"
            onClick={() => void refresh()}
            aria-label={tr("check_again")}
            title={tr("check_again")}
          >
            <RefreshCw className="h-4 w-4" aria-hidden />
          </Button>
          <Button
            variant="danger"
            onClick={() => remove(c.addr)}
            aria-label={tr("remove")}
            title={tr("remove")}
          >
            <Trash2 className="h-4 w-4" aria-hidden />
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div className="flex flex-col gap-1">
          {status.state === "checking" && <StatusDot tone="idle" label={tr("checking")} />}
          {status.state === "done" && helperUp && !helperOld && (
            <StatusDot
              tone={needsPairing ? "warn" : "good"}
              label={
                helperVersion
                  ? tr("helper_running_version", { version: helperVersion })
                  : tr("helper_running")
              }
            />
          )}
          {status.state === "done" && helperOld && (
            <StatusDot tone="warn" label={tr("helper_old", { version: helperVersion ?? "" })} />
          )}
          {status.state === "done" && !helperUp && (
            <StatusDot tone="warn" label={tr("helper_not_running")} />
          )}
          {status.state === "error" && (
            <StatusDot tone="bad" label={tr(status.messageKey)} />
          )}
          {details && <p className="text-sm text-[var(--color-muted)]">{details}</p>}
        </div>

        {selected && (
          <p className="text-xs font-medium text-[var(--color-accent-bright)]">{tr("console_in_use")}</p>
        )}

        {needsPairing && <PairForm addr={c.addr} onPaired={() => void refresh()} />}

        {status.state !== "checking" && (!helperUp || helperOld) && (
          <div className="flex flex-col gap-2">
            <p className="text-sm text-[var(--color-muted)]">
              {helperOld ? tr("helper_old_hint", { version: engineVersion ?? "" }) : tr("send_helper_hint")}
            </p>
            <div>
              <Button variant="primary" onClick={send} disabled={sending}>
                {sending ? (
                  <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
                ) : (
                  <Send className="h-4 w-4" aria-hidden />
                )}
                {sending ? tr("sending_helper") : tr("send_helper")}
              </Button>
            </div>
          </div>
        )}
        {sendResult && (
          <p
            role="status"
            className={clsx(
              "text-sm",
              sendResult.ok ? "text-[var(--color-good)]" : "text-[var(--color-bad)]",
            )}
          >
            {sendResult.text}
          </p>
        )}
      </div>
    </Card>
  );
}

/** The helper runs but this engine didn't send it: the PS4 shows a code on the TV to type here. */
function PairForm({ addr, onPaired }: { addr: string; onPaired: () => void }) {
  const tr = useTr();
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    const trimmed = code.trim();
    if (!trimmed) {
      setError(tr("pair_code_empty"));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      await pairConsole(addr, trimmed);
      logAction("paired");
      setCode("");
      onPaired();
    } catch (err) {
      setError(errorText(tr, err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      onSubmit={(e) => void submit(e)}
      className="flex flex-col gap-2 rounded-[var(--radius-field)] bg-[var(--color-warn-soft)] p-3"
      noValidate
    >
      <p className="text-sm font-medium">{tr("pair_title")}</p>
      <p className="text-sm text-[var(--color-muted)]">{tr("pair_hint")}</p>
      <div className="flex flex-col gap-2 sm:flex-row">
        <input
          className={clsx(fieldClass, "font-mono tracking-widest sm:max-w-48")}
          value={code}
          onChange={(e) => setCode(e.target.value)}
          aria-label={tr("pair_code")}
          placeholder={tr("pair_code")}
          inputMode="numeric"
          autoComplete="one-time-code"
          maxLength={16}
          dir="ltr"
        />
        <Button type="submit" variant="primary" disabled={busy}>
          {busy ? (
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          ) : (
            <KeyRound className="h-4 w-4" aria-hidden />
          )}
          {tr("pair")}
        </Button>
      </div>
      {error && (
        <p role="alert" className="text-sm text-[var(--color-bad)]">
          {error}
        </p>
      )}
    </form>
  );
}
