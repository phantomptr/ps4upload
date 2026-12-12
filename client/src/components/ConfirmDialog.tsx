import { useCallback, useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { AlertTriangle } from "lucide-react";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Dialog } from "./Dialog";

/**
 * Every "are you sure?" in the app, written one way:
 *
 *   const { confirm, dialog } = useConfirm();
 *   …
 *   const ok = await confirm({ title, body, danger: true, confirmLabel: tr("delete") });
 *   if (!ok) return;
 *   …
 *   return <>{…}{dialog}</>;
 *
 * `danger` paints the confirm button red and opens on Cancel, so an Enter still held from the
 * click that asked can't delete anything. `typeToConfirm` asks for a name to be typed first (for
 * the few actions that wipe a lot); `checkbox` adds a box, `required` ones must be ticked first.
 * `ask()` is `confirm()` that also says whether the box was ticked, and `choose()` asks for one of
 * a few `choices` (radio buttons) and resolves to the picked value, or null on Cancel.
 * `cancelAfterMs` answers Cancel by itself after that long: a question nobody is there to answer
 * must not hold up work behind it. A click on the dimmed backdrop, Escape and the close button
 * cancel too. For a plain message use useAlert(), for a line of text usePrompt() (below).
 */
export interface ConfirmOptions {
  title: string;
  body?: ReactNode;
  /** The same as `body` and `danger`, for screens shared with the sibling app. */
  message?: ReactNode;
  destructive?: boolean;
  /** What it acts on (file names), listed and scrolled when long. */
  details?: string[];
  danger?: boolean;
  /** "Confirm" by default; prefer the verb ("Delete", "Restore"). */
  confirmLabel?: string;
  /** "Cancel" by default. */
  cancelLabel?: string;
  /** A third answer between Cancel and Confirm: `ask` resolves unconfirmed with `choice` "other". */
  otherLabel?: string;
  /** The user types this (a game's name) before Confirm works. */
  typeToConfirm?: string;
  checkbox?: { label: string; required?: boolean; initial?: boolean };
  /** Close as a Cancel after this long. */
  cancelAfterMs?: number;
  /** One of these to pick before confirming (radio buttons); asked with `choose`. */
  choices?: ConfirmChoice[];
  /** The choice picked to start with, when not the first (a setting's current value). */
  initialChoice?: string;
}

export interface ConfirmChoice {
  value: string;
  label: string;
  /** A second line under the label. */
  detail?: string;
}

export interface ConfirmResult {
  confirmed: boolean;
  /** The checkbox's state when confirmed (false without one). */
  checked: boolean;
  /** The choice picked when confirmed (null without choices, or on Cancel). */
  choice: string | null;
}

const CANCELLED: ConfirmResult = { confirmed: false, checked: false, choice: null };

/** The choice a question with `choices` starts on: `initial` when it is one of them, else the
 *  first. */
export function startingChoice(choices: readonly ConfirmChoice[], initial?: string): string {
  return (choices.find((c) => c.value === initial) ?? choices[0])?.value ?? "";
}

/** Whether Confirm may be pressed yet. */
export function canConfirm(opts: Pick<ConfirmOptions, "typeToConfirm" | "checkbox">, typed: string, checked: boolean): boolean {
  if (opts.typeToConfirm !== undefined && typed.trim() !== opts.typeToConfirm.trim()) return false;
  if (opts.checkbox?.required && !checked) return false;
  return true;
}

/** Which control a confirm opens on: Cancel for a dangerous action, the name field when one is
 *  asked for, else Confirm (so Enter confirms). */
export function confirmInitialFocus(opts: Pick<ConfirmOptions, "danger" | "typeToConfirm">): "cancel" | "input" | "confirm" {
  if (opts.danger) return opts.typeToConfirm !== undefined ? "input" : "cancel";
  return opts.typeToConfirm !== undefined ? "input" : "confirm";
}

interface Pending extends ConfirmOptions {
  id: number;
  resolve: (r: ConfirmResult) => void;
}

export function useConfirm(): {
  confirm: (opts: ConfirmOptions) => Promise<boolean>;
  ask: (opts: ConfirmOptions) => Promise<ConfirmResult>;
  /** `confirm` with `choices`: the picked value, or null on Cancel. */
  choose: (opts: ConfirmOptions & { choices: ConfirmChoice[] }) => Promise<string | null>;
  dialog: ReactNode;
} {
  const [pending, setPending] = useState<Pending | null>(null);
  const nextId = useRef(0);
  // One question at a time: a second ask while one is open answers the first with Cancel.
  const ask = useCallback(
    (opts: ConfirmOptions) =>
      new Promise<ConfirmResult>((resolve) => {
        setPending((prev) => {
          prev?.resolve(CANCELLED);
          return { ...opts, body: opts.body ?? opts.message, danger: opts.danger ?? opts.destructive, id: ++nextId.current, resolve };
        });
      }),
    [],
  );
  const confirm = useCallback((opts: ConfirmOptions) => ask(opts).then((r) => r.confirmed), [ask]);
  const choose = useCallback(
    (opts: ConfirmOptions & { choices: ConfirmChoice[] }) => ask(opts).then((r) => (r.confirmed ? r.choice : null)),
    [ask],
  );
  const settle = (r: ConfirmResult) => {
    pending?.resolve(r);
    setPending(null);
  };
  const dialog = pending ? <ConfirmBody key={pending.id} opts={pending} onSettle={settle} /> : null;
  return { confirm, ask, choose, dialog };
}

function ConfirmBody({ opts, onSettle }: { opts: ConfirmOptions; onSettle: (r: ConfirmResult) => void }) {
  const tr = useTr();
  const bodyId = useId();
  const [typed, setTyped] = useState("");
  const [checked, setChecked] = useState(!!opts.checkbox?.initial);
  const [picked, setPicked] = useState(() => startingChoice(opts.choices ?? [], opts.initialChoice));
  const choiceName = useId();
  // Answers Cancel by itself after cancelAfterMs.
  const settleRef = useRef(onSettle);
  useEffect(() => {
    settleRef.current = onSettle;
  }, [onSettle]);
  useEffect(() => {
    if (!opts.cancelAfterMs) return;
    const t = setTimeout(() => settleRef.current(CANCELLED), opts.cancelAfterMs);
    return () => clearTimeout(t);
  }, [opts.cancelAfterMs]);
  const cancelRef = useRef<HTMLButtonElement>(null);
  const confirmRef = useRef<HTMLButtonElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const start = confirmInitialFocus(opts);
  const ok = canConfirm(opts, typed, checked);
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (ok) onSettle({ confirmed: true, checked: !!opts.checkbox && checked, choice: opts.choices?.length ? picked : null });
  };
  return (
    <Dialog
      title={opts.title}
      role="alertdialog"
      describedBy={opts.body ? bodyId : undefined}
      onClose={() => onSettle(CANCELLED)}
      initialFocusRef={start === "cancel" ? cancelRef : start === "input" ? inputRef : confirmRef}
    >
      <form onSubmit={submit} className="flex flex-col gap-4" data-testid="confirm-dialog">
        {opts.body && (
          <div id={bodyId} className="flex gap-2 whitespace-pre-line text-sm text-[var(--color-muted)]">
            {opts.danger && <AlertTriangle size={16} className="mt-0.5 shrink-0 text-[var(--color-bad)]" aria-hidden />}
            <div className="min-w-0">{opts.body}</div>
          </div>
        )}
        {opts.details && opts.details.length > 0 && (
          <ul
            className="max-h-48 overflow-auto rounded-[var(--radius-field)] border border-[var(--color-border)] px-3 py-2 font-mono text-xs"
            data-testid="confirm-details"
          >
            {opts.details.map((line, i) => (
              <li key={`${i}-${line}`} className="break-all">
                {line}
              </li>
            ))}
          </ul>
        )}
        {opts.choices && opts.choices.length > 0 && (
          <div role="radiogroup" aria-label={opts.title} className="flex flex-col gap-2" data-testid="confirm-choices">
            {opts.choices.map((c) => (
              <label
                key={c.value}
                className="flex cursor-pointer items-start gap-2 rounded-[var(--radius-field)] border border-[var(--color-border)] px-3 py-2 text-sm"
              >
                <input
                  type="radio"
                  name={choiceName}
                  value={c.value}
                  checked={picked === c.value}
                  onChange={() => setPicked(c.value)}
                  className="mt-0.5"
                  data-testid={`confirm-choice-${c.value}`}
                />
                <span className="min-w-0">
                  <span className="block">{c.label}</span>
                  {c.detail && <span className="block break-all text-xs text-[var(--color-muted)]">{c.detail}</span>}
                </span>
              </label>
            ))}
          </div>
        )}
        {opts.typeToConfirm !== undefined && (
          <label className="flex flex-col gap-1.5 text-sm">
            <span>{tr("confirm_type_name", { name: opts.typeToConfirm })}</span>
            <input
              ref={inputRef}
              value={typed}
              onChange={(e) => setTyped(e.target.value)}
              autoComplete="off"
              spellCheck={false}
              data-testid="confirm-type"
              className="min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
            />
          </label>
        )}
        {opts.checkbox && (
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              checked={checked}
              onChange={(e) => setChecked(e.target.checked)}
              className="mt-0.5"
              data-testid="confirm-check"
            />
            <span>{opts.checkbox.label}</span>
          </label>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            ref={cancelRef}
            variant="ghost"
            onClick={() => onSettle(CANCELLED)}
            data-testid="confirm-cancel"
          >
            {opts.cancelLabel ?? tr("cancel")}
          </Button>
          {opts.otherLabel && (
            <Button variant="secondary" onClick={() => onSettle({ confirmed: false, checked: false, choice: "other" })} data-testid="confirm-other">
              {opts.otherLabel}
            </Button>
          )}
          <Button
            ref={confirmRef}
            type="submit"
            variant={opts.danger ? "danger" : "primary"}
            disabled={!ok}
            data-testid="confirm-ok"
          >
            {opts.confirmLabel ?? tr("confirm")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

export interface AlertOptions {
  title: string;
  body?: ReactNode;
  /** The same as `body` and `danger`, for screens shared with the sibling app. */
  message?: ReactNode;
  destructive?: boolean;
  /** "OK" by default. */
  okLabel?: string;
  /** Closes by itself after this long. */
  cancelAfterMs?: number;
}

/**
 * A message with one button, in the app's own dialog (never the browser's `alert`):
 *
 *   const { alert, dialog } = useAlert();
 *   await alert({ title, body });
 */
export function useAlert(): { alert: (opts: AlertOptions) => Promise<void>; dialog: ReactNode } {
  const [pending, setPending] = useState<(AlertOptions & { id: number; resolve: () => void }) | null>(null);
  const nextId = useRef(0);
  const alert = useCallback(
    (opts: AlertOptions) =>
      new Promise<void>((resolve) => {
        setPending((prev) => {
          prev?.resolve();
          return { ...opts, id: ++nextId.current, resolve };
        });
      }),
    [],
  );
  const close = () => {
    pending?.resolve();
    setPending(null);
  };
  const dialog = pending ? <AlertBody key={pending.id} opts={pending} onClose={close} /> : null;
  return { alert, dialog };
}

function AlertBody({ opts, onClose }: { opts: AlertOptions; onClose: () => void }) {
  const tr = useTr();
  const bodyId = useId();
  const okRef = useRef<HTMLButtonElement>(null);
  const closeRef = useRef(onClose);
  useEffect(() => {
    closeRef.current = onClose;
  }, [onClose]);
  useEffect(() => {
    if (!opts.cancelAfterMs) return;
    const t = setTimeout(() => closeRef.current(), opts.cancelAfterMs);
    return () => clearTimeout(t);
  }, [opts.cancelAfterMs]);
  return (
    <Dialog title={opts.title} role="alertdialog" describedBy={opts.body ? bodyId : undefined} onClose={onClose} initialFocusRef={okRef}>
      <div className="flex flex-col gap-4" data-testid="alert-dialog">
        {opts.body && (
          <div id={bodyId} className="whitespace-pre-line text-sm text-[var(--color-muted)]">
            {opts.body}
          </div>
        )}
        <div className="flex justify-end">
          <Button ref={okRef} variant="primary" onClick={onClose} data-testid="alert-ok">
            {opts.okLabel ?? tr("ok")}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

export interface PromptOptions {
  title: string;
  body?: ReactNode;
  /** The same as `body` and `danger`, for screens shared with the sibling app. */
  message?: ReactNode;
  destructive?: boolean;
  /** What the field starts with. */
  defaultValue?: string;
  placeholder?: string;
  /** The field's name for screen readers (the title by default). */
  label?: string;
  /** "OK" by default. */
  okLabel?: string;
  /** "Cancel" by default. */
  cancelLabel?: string;
  /** Close as a Cancel after this long. */
  cancelAfterMs?: number;
  /** Whether OK may be pressed with this text (not empty, by default). */
  valid?: (value: string) => boolean;
}

/**
 * Asks for a line of text, in the app's own dialog (never the browser's `prompt`). Resolves to
 * the text (trimmed), or null on Cancel, Escape, a click on the backdrop or the time running out.
 */
export function usePrompt(): { prompt: (opts: PromptOptions) => Promise<string | null>; dialog: ReactNode } {
  const [pending, setPending] = useState<(PromptOptions & { id: number; resolve: (v: string | null) => void }) | null>(null);
  const nextId = useRef(0);
  const prompt = useCallback(
    (opts: PromptOptions) =>
      new Promise<string | null>((resolve) => {
        setPending((prev) => {
          prev?.resolve(null);
          return { ...opts, id: ++nextId.current, resolve };
        });
      }),
    [],
  );
  const settle = (v: string | null) => {
    pending?.resolve(v);
    setPending(null);
  };
  const dialog = pending ? <PromptBody key={pending.id} opts={pending} onSettle={settle} /> : null;
  return { prompt, dialog };
}

/** Whether a prompt's OK may be pressed with `value`. */
export function promptValid(opts: Pick<PromptOptions, "valid">, value: string): boolean {
  return opts.valid ? opts.valid(value) : value.trim() !== "";
}

function PromptBody({ opts, onSettle }: { opts: PromptOptions; onSettle: (v: string | null) => void }) {
  const tr = useTr();
  const bodyId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const [value, setValue] = useState(opts.defaultValue ?? "");
  const settleRef = useRef(onSettle);
  useEffect(() => {
    settleRef.current = onSettle;
  }, [onSettle]);
  useEffect(() => {
    if (!opts.cancelAfterMs) return;
    const t = setTimeout(() => settleRef.current(null), opts.cancelAfterMs);
    return () => clearTimeout(t);
  }, [opts.cancelAfterMs]);
  const ok = promptValid(opts, value);
  return (
    <Dialog title={opts.title} describedBy={opts.body ? bodyId : undefined} onClose={() => onSettle(null)} initialFocusRef={inputRef}>
      <form
        className="flex flex-col gap-4"
        data-testid="prompt-dialog"
        onSubmit={(e) => {
          e.preventDefault();
          if (ok) onSettle(value.trim());
        }}
      >
        {opts.body && (
          <div id={bodyId} className="whitespace-pre-line text-sm text-[var(--color-muted)]">
            {opts.body}
          </div>
        )}
        <input
          ref={inputRef}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          placeholder={opts.placeholder}
          aria-label={opts.label ?? opts.title}
          autoComplete="off"
          spellCheck={false}
          data-testid="prompt-input"
          className="min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
        />
        <div className="flex flex-wrap justify-end gap-2">
          <Button variant="ghost" onClick={() => onSettle(null)} data-testid="prompt-cancel">
            {opts.cancelLabel ?? tr("cancel")}
          </Button>
          <Button type="submit" variant="primary" disabled={!ok} data-testid="prompt-ok">
            {opts.okLabel ?? tr("ok")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
