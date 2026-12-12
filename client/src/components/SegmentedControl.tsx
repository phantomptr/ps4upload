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
}

/**
 * Pick one of a few views or modes (list / grid, all / failed). A radio group: Left and Right
 * move the choice, only the chosen one is in the Tab order. Up and Down are left alone, so on a
 * TV they leave the row. Sections of a screen are Tabs instead.
 */
export function SegmentedControl({ segments, value, onChange, ariaLabel, className }: SegmentedControlProps) {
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
        "inline-flex flex-wrap items-center gap-1 rounded-[var(--radius-control)] bg-[var(--color-surface-3)] p-1",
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
              checked
                ? "bg-[var(--color-surface-raised)] text-[var(--color-text)] shadow-[var(--shadow-1)]"
                : "text-[var(--color-muted)] hover:text-[var(--color-text)]",
            )}
          >
            {Icon && <Icon size={12} aria-hidden="true" />}
            {seg.label}
          </button>
        );
      })}
    </div>
  );
}
