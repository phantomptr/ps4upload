import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import clsx from "clsx";
import { ArrowUpDown, Check, Copy, Download, Loader2, Pause, Play, MessageSquareText, RefreshCw, Rocket, ScrollText, Terminal, Trash2, type LucideIcon } from "lucide-react";
import {
  EngineError,
  getDetailedLogs,
  getHelperLog,
  getHelperLogLevel,
  setDetailedLogs,
  setHelperLogLevel,
  getKernelLog,
  getRecentLogs,
  type EngineLogLine,
  type HelperLog,
  type HelperLogFile,
  type LogLevel,
} from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { ActionFailed, EmptyState, ErrorCard, OpenConnectionLink, type FailedAction } from "../components";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { Tabs } from "../components/Tabs";
import { formatBytes } from "../lib/format";
import { afterMark, clearMark, setClearMark } from "../lib/logClear";
import { saveTextFile } from "../lib/desktop";
import { useTr } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

type Tab = "engine" | "kernel" | HelperLogFile;

const TABS: { id: Tab; key: string; icon: LucideIcon }[] = [
  { id: "engine", key: "logs_tab_engine", icon: ScrollText },
  { id: "kernel", key: "logs_tab_kernel", icon: Terminal },
  { id: "startup", key: "logs_tab_startup", icon: Rocket },
  { id: "stderr", key: "logs_tab_stderr", icon: MessageSquareText },
  { id: "events", key: "logs_tab_events", icon: ArrowUpDown },
];

/** The lowest level shown; "all" shows every line. */
type Filter = "all" | "info" | "warn" | "error";

const RANK: Record<LogLevel, number> = { error: 0, warn: 1, info: 2, debug: 3, trace: 4 };
const FILTER_RANK: Record<Filter, number> = { all: 4, info: 2, warn: 1, error: 0 };

const ENGINE_REFRESH_MS = 2000;

function shown(lines: EngineLogLine[], filter: Filter): EngineLogLine[] {
  return lines.filter((l) => RANK[l.level] <= FILTER_RANK[filter]);
}

function pad(n: number, w = 2): string {
  return String(n).padStart(w, "0");
}

function engineLineText(l: EngineLogLine): string {
  const d = new Date(l.ts);
  const time = `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${pad(d.getMilliseconds(), 3)}`;
  return `${time} ${l.level.toUpperCase().padEnd(5)} ${l.source}: ${l.message}`;
}

export default function Logs() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  const [tab, setTab] = useState<Tab>("engine");

  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_logs")} description={tr("logs_intro")} />
      <Tabs
        size="sm"
        ariaLabel={tr("nav_logs")}
        value={tab}
        onChange={(id) => setTab(id as Tab)}
        tabs={TABS.map((t) => ({ id: t.id, icon: t.icon, label: tr(t.key) }))}
      />
      {tab === "engine" ? (
        <EngineLog />
      ) : ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          {tab === "kernel" ? (
            <KernelLogView key={ps4.addr} addr={ps4.addr} />
          ) : (
            <>
              <HelperLogView key={`${ps4.addr}/${tab}`} addr={ps4.addr} file={tab} />
              <LogLevelCard key={`level-${ps4.addr}`} addr={ps4.addr} />
            </>
          )}
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

function CopyButton({ text }: { text: string }) {
  const tr = useTr();
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  useEffect(() => {
    if (state === "idle") return;
    const id = setTimeout(() => setState("idle"), 2000);
    return () => clearTimeout(id);
  }, [state]);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setState("copied");
    } catch {
      setState("failed");
    }
  };
  return (
    <Button onClick={() => void copy()} disabled={!text}>
      {state === "copied" ? <Check className="h-4 w-4" aria-hidden /> : <Copy className="h-4 w-4" aria-hidden />}
      {state === "copied" ? tr("logs_copied") : state === "failed" ? tr("logs_copy_failed") : tr("logs_copy")}
    </Button>
  );
}

/** Clears the view: what is in the log now is not shown again on this device. The log itself
 *  stays, so a bug report still has it. */
function ClearButton({ onClear, disabled }: { onClear: () => void; disabled: boolean }) {
  const tr = useTr();
  return (
    <Button onClick={onClear} disabled={disabled}>
      <Trash2 className="h-4 w-4" aria-hidden />
      {tr("activity_clear")}
    </Button>
  );
}

/** A log's text from where it was last cleared, and Clear. */
function useClearedText(key: string, full: string): [string, () => void] {
  const [mark, setMark] = useState(() => clearMark(key));
  const clear = () => setMark(setClearMark(key, full));
  return [afterMark(full, mark), clear];
}

/** Monospace lines, newest at the bottom; follows new lines unless the user scrolled up. */
function LogBox({ children, version }: { children: ReactNode; version: unknown }) {
  const ref = useRef<HTMLPreElement>(null);
  const follow = useRef(true);
  useLayoutEffect(() => {
    const el = ref.current;
    if (el && follow.current) el.scrollTop = el.scrollHeight;
  }, [version]);
  return (
    <pre
      ref={ref}
      dir="ltr"
      tabIndex={0}
      onScroll={(e) => {
        const el = e.currentTarget;
        follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
      }}
      className="max-h-[60vh] min-h-48 overflow-auto rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap break-all"
    >
      {children}
    </pre>
  );
}

/** The engine's detailed logs, off by themselves after a day. Not shown for an engine without. */
function DetailedLogs() {
  const tr = useTr();
  const [on, setOn] = useState<boolean | null>(null);
  const [error, setError] = useState<unknown>(null);
  useEffect(() => {
    let gone = false;
    getDetailedLogs({ quiet: true })
      .then((v) => !gone && setOn(v))
      .catch(() => undefined);
    return () => {
      gone = true;
    };
  }, []);
  if (on === null) return null;
  const change = (next: boolean) => {
    setError(null);
    setDetailedLogs(next)
      .then(setOn)
      .catch((e: unknown) => setError(e ?? new Error("failed")));
  };
  return (
    <div className="mb-3 flex flex-col gap-1 text-sm">
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={on} onChange={(e) => change(e.target.checked)} />
        <span>{tr("logs_detailed")}</span>
      </label>
      <p className="text-xs text-[var(--color-muted)]">{tr("logs_detailed_hint")}</p>
      {error !== null && <ErrorCard error={error} onDismiss={() => setError(null)} />}
    </div>
  );
}

function EngineLog() {
  const tr = useTr();
  const [lines, setLines] = useState<EngineLogLine[] | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [filter, setFilter] = useState<Filter>("all");
  /** Bumped by Retry: reads the log again now. */
  const [nudge, setNudge] = useState(0);

  useEffect(() => {
    let cancelled = false;
    const load = () => {
      if (typeof document !== "undefined" && document.visibilityState === "hidden") return;
      getRecentLogs(1000)
        .then((l) => {
          if (cancelled) return;
          setLines(l);
          setError(null);
        })
        .catch((e: unknown) => !cancelled && setError(e ?? new Error("failed")));
    };
    load();
    const id = setInterval(load, ENGINE_REFRESH_MS);
    document.addEventListener("visibilitychange", load);
    return () => {
      cancelled = true;
      clearInterval(id);
      document.removeEventListener("visibilitychange", load);
    };
  }, [nudge]);

  const [clearedAt, setClearedAt] = useState(() => Number(clearMark("engine")) || 0);
  const visible = lines ? shown(lines, filter).filter((l) => l.ts > clearedAt) : [];
  const clear = () => {
    const newest = Math.max(0, ...(lines ?? []).map((l) => l.ts));
    setClearMark("engine", String(newest));
    setClearedAt(newest);
  };
  const text = visible.map(engineLineText).join("\n");
  const last = visible.length ? visible[visible.length - 1].ts : 0;

  return (
    <Card
      title={tr("logs_tab_engine")}
      actions={
        <>
          <select
            className="min-h-9 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
            value={filter}
            onChange={(e) => setFilter(e.target.value as Filter)}
            aria-label={tr("logs_level")}
          >
            <option value="all">{tr("logs_level_all")}</option>
            <option value="info">{tr("logs_level_info")}</option>
            <option value="warn">{tr("logs_level_warn")}</option>
            <option value="error">{tr("logs_level_error")}</option>
          </select>
          <CopyButton text={text} />
          <ClearButton onClear={clear} disabled={visible.length === 0} />
        </>
      }
    >
      <p className="mb-3 text-xs text-[var(--color-muted)]">{tr("logs_engine_hint")}</p>
      <DetailedLogs />
      {error !== null && (
        <div className="mb-2">
          <ErrorCard error={error} onRetry={() => setNudge((n) => n + 1)} />
        </div>
      )}
      {lines === null && error === null ? (
        <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          {tr("checking")}
        </p>
      ) : (
        <LogBox version={`${visible.length}/${last}`}>
          {visible.length === 0 ? (
            <span className="text-[var(--color-muted)]">{tr("logs_empty")}</span>
          ) : (
            visible.map((l, i) => (
              <div
                key={i}
                className={clsx(
                  l.level === "error" && "text-[var(--color-bad)]",
                  l.level === "warn" && "text-[var(--color-warn)]",
                  (l.level === "debug" || l.level === "trace") && "text-[var(--color-muted)]",
                )}
              >
                {engineLineText(l)}
              </div>
            ))
          )}
        </LogBox>
      )}
    </Card>
  );
}

type HelperState =
  | { state: "loading" }
  | { state: "ok"; log: HelperLog }
  | { state: "not_running" }
  | { state: "missing" }
  | { state: "error"; error: unknown };

function HelperLogView({ addr, file }: { addr: string; file: HelperLogFile }) {
  const tr = useTr();
  const [s, setS] = useState<HelperState>({ state: "loading" });
  const [loading, setLoading] = useState(false);

  const load = useCallback(async () => {
    setLoading(true);
    try {
      setS({ state: "ok", log: await getHelperLog(addr, file) });
    } catch (e) {
      if (e instanceof EngineError && e.reason === "helper_not_running") setS({ state: "not_running" });
      else if (e instanceof EngineError && e.reason === "not_found") setS({ state: "missing" });
      else setS({ state: "error", error: e });
    } finally {
      setLoading(false);
    }
  }, [addr, file]);

  useEffect(() => {
    void load();
  }, [load]);

  const tab = TABS.find((t) => t.id === file);
  const [text, clear] = useClearedText(`${addr}/${file}`, s.state === "ok" ? s.log.text : "");

  return (
    <Card
      title={tab ? tr(tab.key) : file}
      actions={
        <>
          <Button onClick={() => void load()} disabled={loading}>
            {loading ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            ) : (
              <RefreshCw className="h-4 w-4" aria-hidden />
            )}
            {tr("logs_refresh")}
          </Button>
          <CopyButton text={text} />
          <ClearButton onClear={clear} disabled={!text} />
        </>
      }
    >
      {s.state === "ok" && (
        <p className="mb-3 text-xs text-[var(--color-muted)]">
          <span className="font-mono" dir="ltr">
            {s.log.path}
          </span>
          {" · "}
          {formatBytes(s.log.size)}
          {s.log.truncated && <> · {tr("logs_truncated")}</>}
        </p>
      )}
      {s.state === "loading" && (
        <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          {tr("checking")}
        </p>
      )}
      {s.state === "not_running" && (
        <div className="text-sm">
          <p>{tr("logs_helper_not_running")}</p>
          <div className="mt-2">
            <OpenConnectionLink onBack={() => void load()} />
          </div>
        </div>
      )}
      {s.state === "missing" && <EmptyState title={tr("logs_not_there")} />}
      {s.state === "error" && <ErrorCard error={s.error} onRetry={() => void load()} retrying={loading} />}
      {s.state === "ok" && (
        <LogBox version={text}>
          {text ? text : <span className="text-[var(--color-muted)]">{tr("logs_empty")}</span>}
        </LogBox>
      )}
    </Card>
  );
}

/** How often Play reads the kernel log again. */
const KERNEL_LIVE_MS = 3000;

/** The PS4 kernel's log (its message buffer), read through the helper; reading it takes nothing
 *  away. Play reads it again every few seconds; the box shows only the lines with what is typed. */
function KernelLogView({ addr }: { addr: string }) {
  const tr = useTr();
  const [full, setText] = useState<string | null>(null);
  const [seen, clear] = useClearedText(`${addr}/kernel`, full ?? "");
  const text = full === null ? null : seen;
  const [error, setError] = useState<unknown>(null);
  const [loading, setLoading] = useState(false);
  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      setText(await getKernelLog(addr));
    } catch (e) {
      setError(e ?? new Error("failed"));
    } finally {
      setLoading(false);
    }
  }, [addr]);
  useEffect(() => {
    void load();
  }, [load]);
  // Live: read again every few seconds while shown (reading takes nothing away from the PS4).
  const [live, setLive] = useState(false);
  useEffect(() => {
    if (!live) return;
    const t = setInterval(() => document.visibilityState === "visible" && void load(), KERNEL_LIVE_MS);
    return () => clearInterval(t);
  }, [live, load]);
  const [filter, setFilter] = useState("");
  const lines = (text ?? "").split("\n");
  const kept = filter.trim() ? lines.filter((l) => l.toLowerCase().includes(filter.trim().toLowerCase())) : lines;
  const shownText = kept.join("\n");
  const save = () => void saveTextFile(`ps4-kernel-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-")}.log`, tr("logs_download"), shownText);
  return (
    <Card
      title={tr("logs_tab_kernel")}
      actions={
        <>
          <Button onClick={() => setLive((v) => !v)} aria-pressed={live} data-testid="kernel-live">
            {live ? <Pause className="h-4 w-4" aria-hidden /> : <Play className="h-4 w-4" aria-hidden />}
            {tr(live ? "klog_pause" : "klog_play")}
          </Button>
          <Button onClick={save} disabled={!shownText}>
            <Download className="h-4 w-4" aria-hidden />
            {tr("logs_download")}
          </Button>
          <Button onClick={() => void load()} disabled={loading}>
            {loading ? <Loader2 className="h-4 w-4 animate-spin" aria-hidden /> : <RefreshCw className="h-4 w-4" aria-hidden />}
            {tr("logs_refresh")}
          </Button>
          <CopyButton text={shownText} />
          <ClearButton onClear={clear} disabled={!text} />
        </>
      }
    >
      <p className="mb-3 text-xs text-[var(--color-muted)]">{tr("logs_kernel_hint")}</p>
      <input
        type="search"
        value={filter}
        onChange={(e) => setFilter(e.target.value)}
        placeholder={tr("logs_filter_text")}
        aria-label={tr("logs_filter_text")}
        dir="ltr"
        className="mb-3 min-h-9 w-full max-w-sm rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 text-sm"
      />
      {error !== null && <ErrorCard error={error} onRetry={() => void load()} retrying={loading} />}
      {text === null && error === null && <p className="text-sm text-[var(--color-muted)]">{tr("checking")}</p>}
      {text !== null && (
        <LogBox version={shownText}>{shownText ? shownText : <span className="text-[var(--color-muted)]">{tr("logs_empty")}</span>}</LogBox>
      )}
    </Card>
  );
}

/** The helper's log levels, from 1 (errors only) to 5 (everything). */
const LEVELS = [1, 2, 3, 4, 5] as const;
/** A level above normal goes back to normal after this long, so the logs do not fill up. */
const DETAIL_FOR_S = 3600;

/** How much the helper writes to its logs. More detail is for chasing a problem: it goes back to
 *  normal after an hour by itself. */
function LogLevelCard({ addr }: { addr: string }) {
  const tr = useTr();
  const [level, setLevel] = useState<number | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [failed, setFailed] = useState<FailedAction | null>(null);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const load = useCallback(async () => {
    setError(null);
    try {
      setLevel((await getHelperLogLevel(addr)).level);
    } catch (e) {
      setError(e ?? new Error("failed"));
    }
  }, [addr]);
  useEffect(() => {
    void load();
  }, [load]);
  const choose = async (next: number) => {
    setBusy(true);
    setSaved(false);
    setFailed(null);
    try {
      const r = await setHelperLogLevel(addr, next, next > 3 ? DETAIL_FOR_S : undefined);
      setLevel(r.level);
      setSaved(true);
    } catch (e) {
      setFailed({ action: tr("logs_level_detail"), error: e });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card title={tr("logs_level_card")}>
      <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("logs_level_card_intro")}</p>
      {error !== null && (
        <div className="mb-3">
          <ErrorCard error={error} onRetry={() => void load()} />
        </div>
      )}
      {failed && (
        <div className="mb-3">
          <ActionFailed failed={failed} onDismiss={() => setFailed(null)} />
        </div>
      )}
      <label className="flex flex-wrap items-center gap-2 text-sm">
        <span>{tr("logs_level_detail")}</span>
        <select
          className="min-h-9 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-2 text-sm"
          value={level ?? ""}
          disabled={level === null || busy}
          onChange={(e) => void choose(Number(e.target.value))}
        >
          {level === null && <option value="">{tr("checking")}</option>}
          {LEVELS.map((l) => (
            <option key={l} value={l}>
              {tr(`logs_helper_level_${l}`)}
            </option>
          ))}
        </select>
        {busy && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
      </label>
      {level !== null && level > 3 && (
        <p className="mt-2 text-xs text-[var(--color-muted)]">{tr("logs_level_back_normal")}</p>
      )}
      {saved && (
        <p role="status" className="mt-2 text-xs text-[var(--color-good)]">
          {tr("logs_level_saved")}
        </p>
      )}
    </Card>
  );
}
