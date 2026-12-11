/**
 * Shell: type commands that run on the PS4, in the helper's own built-in shell (payload/src/
 * shell.c: the PS4 has no /bin/sh a payload may use). The engine takes them from its own computer
 * only (net.rs STRICT_LOCAL).
 */
import { useCallback, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { AlertTriangle, Send, TerminalSquare, Trash2 } from "lucide-react";
import { shellRun, type ShellResult } from "../../api/engine";
import { Button, EmptyState, Spinner } from "../../components";
import { PageHeader } from "../../components/Card";
import { ConsoleLine, NeedConsole } from "../../components/NeedConsole";
import { SendHelperHere } from "../../components/SendHelperHere";
import { errorText } from "../../lib/errorText";
import { useFormatDate } from "../../lib/formatDate";
import { lightKey, useConsoleRuntime } from "../../state/consoleStatus";
import type { SavedConsole } from "../../state/consoles";
import { useTr } from "../../state/lang";
import { useSelectedConsole } from "../../state/selectedConsole";
import { runSequence } from "./shellSequence";

interface HistoryEntry {
  id: string;
  cmd: string;
  whenMs: number;
  durationMs?: number;
  result?: ShellResult;
  error?: string;
}

/** Commands kept on screen. */
const KEEP = 50;

export default function Shell() {
  const ps4 = useSelectedConsole();
  // A session (its folder, what it printed) belongs to one PS4.
  return <ShellView key={ps4?.addr ?? ""} ps4={ps4} />;
}

function ShellView({ ps4 }: { ps4: SavedConsole | null }) {
  const tr = useTr();
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  return (
    <div className="app-page flex h-full flex-col">
      <PageHeader
        icon={TerminalSquare}
        title={tr("shell_title")}
        description={`${tr("shell_description")} ${tr("np_untested")}`}
        right={
          <Button
            variant="ghost"
            size="sm"
            leftIcon={<Trash2 size={12} aria-hidden />}
            onClick={() => setHistory([])}
            disabled={history.length === 0}
          >
            {tr("shell_clear")}
          </Button>
        }
      />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <Gate ps4={ps4}>
            <Session ps4={ps4} history={history} setHistory={setHistory} />
          </Gate>
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

/** The commands run in the helper: without it there is nowhere to type them. What was typed
 *  before stays while it is away. */
function Gate({ ps4, children }: { ps4: SavedConsole; children: ReactNode }) {
  const tr = useTr();
  const { light } = useConsoleRuntime(ps4.addr);
  const ready = light === "up" || light === "unknown";
  return (
    <>
      {!ready && (
        <EmptyState icon={TerminalSquare} title={tr(lightKey(light))} body={tr("home_needs_helper_short")} action={light === "idle" ? <SendHelperHere addr={ps4.addr} name={ps4.name} /> : undefined} />
      )}
      <div className={ready ? "contents" : "hidden"}>{children}</div>
    </>
  );
}

function Session({
  ps4,
  history,
  setHistory,
}: {
  ps4: SavedConsole;
  history: HistoryEntry[];
  setHistory: (f: (prev: HistoryEntry[]) => HistoryEntry[]) => void;
}) {
  const tr = useTr();
  const [cmd, setCmd] = useState("");
  const [busy, setBusy] = useState(false);
  const [cursor, setCursor] = useState<number | null>(null);
  const [cwd, setCwd] = useState("/");
  const inputRef = useRef<HTMLInputElement>(null);
  const outputRef = useRef<HTMLDivElement>(null);
  const session = useRef("");

  // The newest line in view, and back to the field (which was disabled while it ran).
  useEffect(() => {
    if (outputRef.current) outputRef.current.scrollTop = outputRef.current.scrollHeight;
  }, [history]);
  const ran = useRef(false);
  useEffect(() => {
    if (!busy && ran.current) inputRef.current?.focus();
  }, [busy]);

  const send = useCallback(async () => {
    const typed = cmd.trim();
    if (!typed || busy) return;
    session.current ||= `shell-${Date.now()}-${Math.random().toString(36).slice(2)}`;
    const id = `${Date.now()}-${Math.random()}`;
    const done = (patch: Partial<HistoryEntry>) => setHistory((prev) => prev.map((h) => (h.id === id ? { ...h, ...patch } : h)));
    setHistory((prev) => [...prev, { id, cmd: typed, whenMs: Date.now() }].slice(-KEEP));
    ran.current = true;
    setBusy(true);
    setCmd("");
    setCursor(null);
    const t0 = performance.now();
    const r = await runSequence(typed, cwd, (part, here) => shellRun(ps4.addr, part, session.current, here));
    setCwd(r.cwd);
    done({
      durationMs: performance.now() - t0,
      ...(r.result ? { result: r.result } : {}),
      ...(r.error ? { error: errorText(tr, r.error) } : {}),
    });
    setBusy(false);
  }, [busy, cmd, cwd, ps4.addr, setHistory, tr]);

  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.nativeEvent.isComposing) return;
    if (e.key === "Enter") {
      e.preventDefault();
      void send();
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      if (history.length === 0) return;
      e.preventDefault();
      if (e.key === "ArrowUp") {
        const next = cursor === null ? history.length - 1 : Math.max(0, cursor - 1);
        setCursor(next);
        setCmd(history[next].cmd);
      } else if (cursor !== null) {
        const next = cursor + 1;
        setCursor(next >= history.length ? null : next);
        setCmd(next >= history.length ? "" : history[next].cmd);
      }
    }
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <div
        ref={outputRef}
        role="log"
        aria-label={tr("shell_title")}
        tabIndex={0}
        dir="ltr"
        data-testid="shell-output"
        className="min-h-40 flex-1 overflow-auto rounded-[var(--radius-card)] border border-[var(--color-border)] bg-[var(--color-surface)] p-3 font-mono text-xs"
      >
        {history.length === 0 ? (
          <div className="text-[var(--color-muted)]" dir="auto">
            {tr("shell_empty")}
          </div>
        ) : (
          <ul className="space-y-3">
            {history.map((h) => (
              <Row key={h.id} entry={h} />
            ))}
          </ul>
        )}
      </div>
      <div className="flex items-center gap-2" dir="ltr">
        <span className="max-w-[35%] truncate font-mono text-xs text-[var(--color-muted)]" title={cwd}>
          {cwd} $
        </span>
        <input
          ref={inputRef}
          type="text"
          value={cmd}
          onChange={(e) => setCmd(e.target.value)}
          onKeyDown={onKey}
          disabled={busy}
          aria-label={tr("shell_placeholder")}
          placeholder={tr("shell_placeholder")}
          spellCheck={false}
          autoCapitalize="off"
          autoCorrect="off"
          autoComplete="off"
          data-testid="shell-input"
          className="min-h-10 min-w-0 flex-1 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 py-2 font-mono text-xs outline-none focus:border-[var(--color-accent)] disabled:opacity-50"
        />
        <Button
          variant="primary"
          leftIcon={busy ? <Spinner size={12} tone="inherit" /> : <Send size={11} aria-hidden />}
          onClick={() => void send()}
          disabled={busy || !cmd.trim()}
        >
          {tr("shell_send")}
        </Button>
      </div>
    </div>
  );
}

function Row({ entry }: { entry: HistoryEntry }) {
  const tr = useTr();
  const date = useFormatDate();
  const { result } = entry;
  return (
    <li>
      <div className="flex flex-wrap items-center gap-2 text-xs text-[var(--color-muted)]">
        <span>{date(entry.whenMs, "time")}</span>
        {entry.durationMs !== undefined && <span>· {Math.round(entry.durationMs)}ms</span>}
        {result && (
          <span className={result.exitCode === 0 ? "text-[var(--color-good)]" : "text-[var(--color-warn)]"}>
            {tr("shell_exit")} {result.exitCode ?? "?"}
          </span>
        )}
        {result?.timedOut && <span className="text-[var(--color-warn)]">{tr("shell_timed_out")}</span>}
      </div>
      <div className="mt-0.5 break-all font-medium text-[var(--color-accent)]">$ {entry.cmd}</div>
      {result?.stdout && <pre className="mt-1 whitespace-pre-wrap break-all text-[var(--color-text)]">{result.stdout}</pre>}
      {entry.error ? (
        <div className="mt-1 flex items-start gap-1 text-[var(--color-bad)]" role="alert">
          <AlertTriangle size={11} className="mt-0.5 shrink-0" aria-hidden />
          <pre className="whitespace-pre-wrap break-words">{entry.error}</pre>
        </div>
      ) : entry.durationMs === undefined ? (
        <div className="mt-1 italic text-[var(--color-muted)]">
          <Spinner size={10} className="me-1 inline" />
          {tr("shell_running")}
        </div>
      ) : (
        !result?.stdout && <div className="mt-1 italic text-[var(--color-muted)]">{tr("shell_no_output")}</div>
      )}
      {result?.truncated && <div className="italic text-[var(--color-muted)]">{tr("shell_cut")}</div>}
    </li>
  );
}
