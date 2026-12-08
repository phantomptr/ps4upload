// Small pieces the MCP & API screen uses and the rest of the app doesn't (yet).
import clsx from "clsx";
import { Search } from "lucide-react";
import type { ReactNode } from "react";

export type Tone = "neutral" | "good" | "warn" | "bad" | "accent";

const BADGE: Record<Tone, string> = {
  neutral: "bg-[var(--color-surface-3)] text-[var(--color-muted)]",
  good: "bg-[var(--color-good-soft)] text-[var(--color-good)]",
  warn: "bg-[var(--color-warn-soft)] text-[var(--color-warn)]",
  bad: "bg-[var(--color-bad-soft)] text-[var(--color-bad)]",
  accent: "bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]",
};

export function Badge({ tone = "neutral", children }: { tone?: Tone; children: ReactNode }) {
  return (
    <span className={clsx("inline-flex items-center rounded-[var(--radius-control)] px-2 py-0.5 text-xs font-medium", BADGE[tone])}>
      {children}
    </span>
  );
}

/** A boxed note: info (accent), warn or bad. */
export function Callout({
  tone = "accent",
  title,
  children,
}: {
  tone?: Extract<Tone, "accent" | "warn" | "bad">;
  title: string;
  children?: ReactNode;
}) {
  const bg =
    tone === "warn"
      ? "bg-[var(--color-warn-soft)]"
      : tone === "bad"
        ? "bg-[var(--color-bad-soft)]"
        : "bg-[var(--color-accent-soft)]";
  return (
    <div className={clsx("flex flex-col gap-2 rounded-[var(--radius-card)] p-4 text-sm", bg)} role={tone === "bad" ? "alert" : undefined}>
      <p className="font-semibold">{title}</p>
      {children && <div className="text-[var(--color-text)]">{children}</div>}
    </div>
  );
}

/** An on/off switch with its label and an optional hint under it. */
export function Toggle({
  checked,
  disabled = false,
  onChange,
  label,
  hint,
}: {
  checked: boolean;
  disabled?: boolean;
  onChange: (checked: boolean) => void;
  label: string;
  hint?: string;
}) {
  return (
    <div className="flex items-start gap-3">
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={label}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={clsx(
          "relative mt-0.5 inline-flex h-6 w-10 shrink-0 items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-50",
          checked ? "bg-[var(--color-accent)]" : "bg-[var(--color-pill)]",
        )}
      >
        <span
          aria-hidden
          className={clsx(
            "inline-block h-5 w-5 rounded-full bg-white shadow transition-transform",
            checked ? "translate-x-[1.125rem] rtl:-translate-x-[1.125rem]" : "translate-x-0.5 rtl:-translate-x-0.5",
          )}
        />
      </button>
      <div className="min-w-0 text-sm">
        <div className="font-medium">{label}</div>
        {hint && <div className="mt-0.5 text-xs text-[var(--color-muted)]">{hint}</div>}
      </div>
    </div>
  );
}

const fieldClass =
  "min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] ps-9 pe-3 text-sm placeholder:text-[var(--color-muted)]";

export function SearchField({
  value,
  onChange,
  label,
}: {
  value: string;
  onChange: (value: string) => void;
  label: string;
}) {
  return (
    <label className="relative block max-w-md">
      <span className="sr-only">{label}</span>
      <Search
        className="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]"
        aria-hidden
      />
      <input type="search" className={fieldClass} placeholder={label} value={value} onChange={(e) => onChange(e.target.value)} />
    </label>
  );
}
