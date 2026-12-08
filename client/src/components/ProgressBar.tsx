import clsx from "clsx";

/** A thin bar; `value` 0..100, or null for "working, amount unknown". */
export function ProgressBar({
  value,
  label,
  tone = "accent",
}: {
  value: number | null;
  label: string;
  tone?: "accent" | "good" | "bad" | "muted";
}) {
  const fill =
    tone === "good"
      ? "bg-[var(--color-good)]"
      : tone === "bad"
        ? "bg-[var(--color-bad)]"
        : tone === "muted"
          ? "bg-[var(--color-muted)]"
          : "bg-[image:var(--accent-fill)]";
  return (
    <div
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={value ?? undefined}
      className="h-1.5 w-full overflow-hidden rounded-full bg-[var(--color-surface-3)]"
    >
      <div
        className={clsx("h-full rounded-full transition-[width] duration-300", fill, value === null && "w-1/3 animate-pulse")}
        style={value === null ? undefined : { width: `${value}%` }}
      />
    </div>
  );
}
