import { useEffect, useRef, useState, type ReactNode } from "react";
import { Check, RefreshCw, Sparkles } from "lucide-react";
import { Link } from "react-router";
import { getAiHelpText } from "../api/engine";
import { recentAppLog } from "../lib/appLog";
import { writeClipboard } from "../lib/clipboard";
import { errorText, needsConnection } from "../lib/errorText";
import { useConsoleRuntime, useConsoleStatusStore } from "../state/consoleStatus";
import { useTr } from "../state/lang";
import { useSelectedAddr, useSelectedConsole } from "../state/selectedConsole";
import { Button } from "./Button";
import { Callout } from "./Callout";
import { ConsoleNextStep } from "./ConsoleNextStep";

interface StatusCardProps {
  title: string;
  detail?: ReactNode;
  action?: ReactNode;
  onDismiss?: () => void;
}

export interface ErrorCardProps {
  /** What failed, in the screen's words ("Couldn't load the saves"). Without it the first line of
   *  `error`'s sentence is the title. */
  title?: string;
  /** Whatever the `catch` got: worded by lib/errorText (the sentence, then a details line). */
  error?: unknown;
  /** The failure where the caller already worded it with errorText(): shown as `error` would be. */
  words?: string;
  /** Extra words under the title, when there is no `error` (or in addition to it). */
  detail?: ReactNode;
  /** Adds a Retry button. Every error from a read the user can repeat should have one. */
  onRetry?: () => void;
  /** The retry is running: its button shows a spinner. */
  retrying?: boolean;
  action?: ReactNode;
  onDismiss?: () => void;
}

/** Splits errorText()'s text into a title and the rest. */
export function errorCardText(
  words: string | undefined,
  title: string | undefined,
): { title: string; detail: string } {
  const text = (words ?? "").trim();
  if (title) return { title, detail: text };
  const [first = "", ...rest] = text.split("\n");
  return { title: first, detail: rest.join("\n") };
}

/** Copies the error with the log around it, as a question to paste into an AI app. The engine
 *  writes the text, with addresses and keys taken out; nothing is sent anywhere. */
function CopyForAi({ title, detail }: { title: string; detail: string }) {
  const tr = useTr();
  const addr = useSelectedAddr();
  const [state, setState] = useState<"idle" | "busy" | "copied" | "failed">("idle");
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = async () => {
    setState("busy");
    const status = addr ? useConsoleStatusStore.getState().byAddr[addr]?.status : undefined;
    const ok = await getAiHelpText({
      title,
      detail,
      appVersion: __APP_VERSION__,
      platform: navigator.userAgent,
      helperVersion: status?.helperVersion,
      firmware: status?.firmware,
      appLog: recentAppLog().slice(-100),
    })
      .then(writeClipboard)
      .catch(() => false);
    setState(ok ? "copied" : "failed");
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setState("idle"), 2000);
  };
  const label = state === "copied" ? "copied" : state === "failed" ? "logs_copy_failed" : "ai_help_copy";
  return (
    <Button
      size="sm"
      variant="ghost"
      // A phone's card can be narrower than this label in some languages.
      className="max-w-full"
      leftIcon={state === "copied" ? <Check size={12} aria-hidden /> : <Sparkles size={12} aria-hidden />}
      loading={state === "busy"}
      title={tr("ai_help_hint")}
      onClick={() => void copy()}
    >
      {tr(label)}
    </Button>
  );
}

/** A screen-level failure (a load, an action), announced at once. Pass the caught `error` and it
 *  is worded for the user; pass `onRetry` and there is a Retry button. Not for one field's
 *  problem: that sits next to the field. */
export function ErrorCard({ title, error, words, detail, onRetry, retrying = false, action, onDismiss }: ErrorCardProps) {
  const tr = useTr();
  const text = errorCardText(error === undefined ? words : errorText(tr, error), title);
  const retry = onRetry ? (
    <Button size="sm" leftIcon={<RefreshCw size={12} aria-hidden />} loading={retrying} onClick={onRetry}>
      {tr("retry")}
    </Button>
  ) : null;
  const body = text.detail || detail ? (
    <>
      {text.detail}
      {text.detail && detail ? "\n" : null}
      {detail}
    </>
  ) : undefined;
  return (
    <Callout
      tone="error"
      title={text.title || tr("err_request_failed")}
      action={
        <div className="flex flex-wrap gap-2">
          {retry}
          {action}
          <CopyForAi title={text.title || tr("err_request_failed")} detail={text.detail} />
        </div>
      }
      onDismiss={onDismiss}
    >
      {body}
    </Callout>
  );
}

/** Something the person pressed that did not work. */
export interface FailedAction {
  /** The button's own words ("Restore"). */
  action: string;
  error: unknown;
}

/** A failed press, apart from a list that could not be read: it says what was pressed, and has no
 *  Retry, which would only read the list again. The button is still there. */
export function ActionFailed({ failed, onDismiss }: { failed: FailedAction; onDismiss: () => void }) {
  const tr = useTr();
  return (
    <ErrorCard
      title={tr("action_failed", { action: failed.action })}
      error={failed.error}
      action={needsConnection(failed.error) ? <OpenConnectionLink /> : undefined}
      onDismiss={onDismiss}
    />
  );
}

/** What to do about "this PS4 does not answer", for an ErrorCard's `action`: the press that helps
 *  now (ConsoleNextStep, for the PS4 on show), and the way to the Connection screen. */
export function OpenConnectionLink({ onClick, onBack }: { onClick?: () => void; /** Its helper answers again: read again what could not be read. */ onBack?: () => void }) {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  const { light } = useConsoleRuntime(ps4?.addr);
  const back = useRef(onBack);
  useEffect(() => {
    back.current = onBack;
  });
  const before = useRef(light);
  useEffect(() => {
    const was = before.current;
    before.current = light;
    if (light === "up" && was !== "up" && was !== "unknown") back.current?.();
  }, [light]);
  return (
    <div className="flex basis-full flex-col items-start gap-2">
      {ps4 && <ConsoleNextStep addr={ps4.addr} name={ps4.name} how="error card" />}
      <Link
        to="/connection"
        onClick={onClick}
        className="inline-flex min-h-7 items-center text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
      >
        {tr("open_connection")}
      </Link>
    </div>
  );
}

/** "Payload sent", "Settings restored". */
export function SuccessCard({ title, detail, action, onDismiss }: StatusCardProps) {
  return (
    <Callout tone="success" title={title} action={action} onDismiss={onDismiss}>
      {detail}
    </Callout>
  );
}

/** "Heads up", rather than "this failed". */
export function WarningCard({ title, detail, action, onDismiss }: StatusCardProps) {
  return (
    <Callout tone="warn" title={title} action={action} onDismiss={onDismiss}>
      {detail}
    </Callout>
  );
}
