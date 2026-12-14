import clsx from "clsx";
import { useId, type KeyboardEvent } from "react";
import type { LucideIcon } from "lucide-react";
import { haptic } from "../lib/haptics";
import { readingKey, rovingIndex } from "./Tabs";

export interface Segment {
  value: string;
  label: string;
  icon?: LucideIcon;
}

export interface SegmentedControlProps {
  segments: Segment[];
  value: string;
  onChange: (value: string) => void;
  ariaLabel?: string;
  className?: string;
  /** On a phone, all of them in one row of equal columns, the icon above the words: a screen's
   *  own tabs, which must never wrap or be cut (three at 360 px in every language). */
  fit?: boolean;
}

/**
 * Pick one of a few views or modes (list / grid, all / failed). A radio group: Left and Right
 * move the choice, only the chosen one is in the Tab order. Up and Down are left alone, so on a
 * TV they leave the row. Sections of a screen are Tabs instead.
 */
export function SegmentedControl({ segments, value, onChange, ariaLabel, className, fit = false }: SegmentedControlProps) {
  const groupId = useId();
  const current = Math.max(
    0,
    segments.findIndex((s) => s.value === value),
  );
  const onKeyDown = (e: KeyboardEvent) => {
    const next = rovingIndex(readingKey(e.key), current, segments.length);
    if (next < 0) return;
    e.preventDefault();
    haptic("selection");
    onChange(segments[next].value);
    document.getElementById(`${groupId}-${next}`)?.focus();
  };
  return (
    <div
      role="radiogroup"
      aria-label={ariaLabel}
      onKeyDown={onKeyDown}
      className={clsx(
        fit ? "grid w-full auto-cols-fr grid-flow-col gap-1 md:inline-flex md:w-auto md:items-center" : "inline-flex flex-wrap items-center gap-1",
        "rounded-[var(--radius-control)] bg-[var(--color-surface-3)] p-1",
        className,
      )}
    >
      {segments.map((seg, i) => {
        const checked = seg.value === value;
        const Icon = seg.icon;
        return (
          <button
            key={seg.value}
            id={`${groupId}-${i}`}
            type="button"
            role="radio"
            aria-checked={checked}
            tabIndex={checked ? 0 : -1}
            onClick={() => {
              haptic("selection");
              onChange(seg.value);
            }}
            className={clsx(
              "inline-flex min-h-8 items-center gap-1.5 rounded-[calc(var(--radius-control)-2px)] px-3 text-xs font-medium transition-colors",
              fit && "max-md:h-auto max-md:min-h-12 max-md:min-w-0 max-md:flex-col max-md:justify-center max-md:gap-1 max-md:px-1 max-md:py-1.5 max-md:text-center max-md:leading-tight",
              checked
                ? "bg-[var(--color-surface-raised)] text-[var(--color-text)] shadow-[var(--shadow-1)]"
                : "text-[var(--color-muted)] hover:text-[var(--color-text)]",
            )}
          >
            {Icon && <Icon size={12} aria-hidden="true" className={fit ? "max-md:h-4 max-md:w-4" : undefined} />}
            {seg.label}
          </button>
        );
      })}
    </div>
  );
}
