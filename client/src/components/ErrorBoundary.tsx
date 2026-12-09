import { Component, type ErrorInfo, type ReactNode } from "react";
import { t as translate } from "../i18n";
import { appLog } from "../lib/appLog";
import { useLangStore } from "../state/lang";

/** Whatever was thrown, as an Error. React hands a boundary any thrown value; a `null` kept as is
 *  reads as "no error", so the boundary renders the children again, they throw again, and React
 *  unmounts the whole tree: the blank window this boundary is there to prevent. */
export function toError(thrown: unknown): Error {
  if (thrown instanceof Error) return thrown;
  if (typeof thrown === "string") return new Error(thrown);
  let text: string;
  try {
    text = thrown === undefined ? "undefined" : (JSON.stringify(thrown) ?? String(thrown));
  } catch {
    text = String(thrown);
  }
  return new Error(`a non-error value was thrown: ${text}`);
}

/** The class components' translator: the current language, English when the key is missing (the
 *  locale may still be loading when something breaks). */
function trBoundary(key: string, fallback: string): string {
  const out = translate(useLangStore.getState().lang, key);
  return out === key ? fallback : out;
}

function logCrash(where: string, err: Error, info: ErrorInfo) {
  const stack = (err.stack ?? "").split("\n").slice(0, 6).join(" | ");
  const component = (info.componentStack ?? "").trim().split("\n").slice(0, 4).join(" | ");
  appLog("error", `${where}: ${err.message}${stack ? ` · ${stack}` : ""}${component ? ` · ${component}` : ""}`);
}

const tryAgainClass =
  "inline-flex min-h-9 items-center rounded-[var(--radius-control)] bg-[var(--color-surface-3)] px-4 text-sm font-medium hover:bg-[var(--color-pill)]";

interface SectionProps {
  children: ReactNode;
  /** What this part is, for the app's log ("screen /games"). */
  logName: string;
  /** A change (another screen, another game) clears the error and renders the children again. */
  resetKey?: unknown;
}

/**
 * A boundary for one part of the window: a screen, or a card on it. A crash there shows a short
 * message with Try again in its place, and the rest of the app (the sidebar, other screens,
 * running transfers) carries on. App.tsx puts one around every screen.
 */
export class SectionErrorBoundary extends Component<SectionProps, { err: Error | null }> {
  state: { err: Error | null } = { err: null };

  static getDerivedStateFromError(thrown: unknown): { err: Error } {
    return { err: toError(thrown) };
  }

  componentDidCatch(thrown: unknown, info: ErrorInfo) {
    logCrash(this.props.logName, toError(thrown), info);
  }

  componentDidUpdate(prev: SectionProps) {
    if (this.state.err && !Object.is(prev.resetKey, this.props.resetKey)) this.setState({ err: null });
  }

  render() {
    const { err } = this.state;
    if (!err) return this.props.children;
    return (
      <div
        role="alert"
        data-testid="section-error"
        className="m-4 rounded-[var(--radius-card)] border border-[var(--color-bad)] bg-[var(--color-bad-soft)] p-4 text-sm sm:m-6"
      >
        <div className="font-semibold text-[var(--color-bad)]">
          {trBoundary(
            "errorboundary_section_failed",
            "This screen hit a problem and was set aside. The rest of the app still works.",
          )}
        </div>
        <div className="mt-1 break-words text-xs text-[var(--color-text)]">{err.message}</div>
        <div className="mt-3 flex flex-wrap gap-2">
          <button type="button" onClick={() => this.setState({ err: null })} className={tryAgainClass}>
            {trBoundary("errorboundary_try_again", "Try again")}
          </button>
        </div>
      </div>
    );
  }
}

interface RootState {
  err: Error | null;
  componentStack: string;
}

/**
 * The last resort, around the whole app: a crash nothing closer caught shows this instead of a
 * blank window, with Try again, Reload window and Report this problem (Bug Report, which adds
 * the app's log, where the crash was written).
 */
export class RootErrorBoundary extends Component<{ children: ReactNode }, RootState> {
  state: RootState = { err: null, componentStack: "" };
  private unsubLang: (() => void) | null = null;

  static getDerivedStateFromError(thrown: unknown): RootState {
    return { err: toError(thrown), componentStack: "" };
  }

  componentDidMount() {
    // A class can't use useTr(): follow the language store so the crash screen follows a switch.
    this.unsubLang = useLangStore.subscribe((s, prev) => {
      if (s.lang !== prev.lang) this.forceUpdate();
    });
  }

  componentWillUnmount() {
    this.unsubLang?.();
    this.unsubLang = null;
  }

  componentDidCatch(thrown: unknown, info: ErrorInfo) {
    logCrash("app", toError(thrown), info);
    this.setState({ componentStack: info.componentStack ?? "" });
  }

  render() {
    const { err, componentStack } = this.state;
    if (!err) return this.props.children;
    return (
      <div role="alert" className="flex min-h-full items-center justify-center p-6">
        <div className="w-full max-w-xl rounded-[var(--radius-panel)] border border-[var(--color-bad)] bg-[var(--color-bad-soft)] p-6">
          <div className="text-base font-semibold text-[var(--color-bad)]">
            {trBoundary("errorboundary_something_wrong", "Something went wrong on this screen.")}
          </div>
          <div className="mt-1 break-words text-sm text-[var(--color-text)]">{err.message}</div>
          <details className="mt-3 text-xs text-[var(--color-muted)]">
            <summary className="cursor-pointer select-none">
              {trBoundary("errorboundary_show_details", "Show details")}
            </summary>
            <pre className="mt-2 max-h-64 overflow-auto whitespace-pre-wrap rounded-[var(--radius-field)] bg-[var(--color-surface)] p-3 font-mono text-xs leading-tight">
              {err.stack ?? err.name}
              {componentStack ? `\n\n${componentStack}` : ""}
            </pre>
          </details>
          <div className="mt-4 flex flex-wrap gap-2" data-testid="errorboundary-actions">
            <button type="button" onClick={() => this.setState({ err: null, componentStack: "" })} className={tryAgainClass}>
              {trBoundary("errorboundary_try_again", "Try again")}
            </button>
            <button type="button" onClick={() => window.location.reload()} className={tryAgainClass}>
              {trBoundary("errorboundary_reload_window", "Reload window")}
            </button>
            <button
              type="button"
              onClick={() => {
                window.location.hash = "#/bug-report";
                this.setState({ err: null, componentStack: "" });
              }}
              className={`${tryAgainClass} text-[var(--color-accent-bright)]`}
            >
              {trBoundary("errorboundary_report", "Report this problem")}
            </button>
          </div>
          <div className="mt-3 text-xs text-[var(--color-muted)]">
            {trBoundary(
              "errorboundary_saved_in_log",
              "This was saved to the app's log. “Report this problem” opens Bug Report, which includes the log.",
            )}
          </div>
        </div>
      </div>
    );
  }
}
