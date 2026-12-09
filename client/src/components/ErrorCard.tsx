import type { ReactNode } from "react";
import { RefreshCw } from "lucide-react";
import { errorText } from "../lib/errorText";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Callout } from "./Callout";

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

/** A screen-level failure (a load, an action), announced at once. Pass the caught `error` and it
 *  is worded for the user; pass `onRetry` and there is a Retry button. Not for one field's
 *  problem: that sits next to the field. */
export function ErrorCard({ title, error, detail, onRetry, retrying = false, action, onDismiss }: ErrorCardProps) {
  const tr = useTr();
  const text = errorCardText(error === undefined ? undefined : errorText(tr, error), title);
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
        retry || action ? (
          <div className="flex flex-wrap gap-2">
            {retry}
            {action}
          </div>
        ) : undefined
      }
      onDismiss={onDismiss}
    >
      {body}
    </Callout>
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
