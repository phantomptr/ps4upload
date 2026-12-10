import { useEffect, useState } from "react";

/**
 * Loading placeholders. A list that takes a moment (the games on a PS4, its processes) used to
 * jump from blank to fully drawn. Placeholders hold the layout's shape so the arrival doesn't
 * move the page, and the shimmer says "working" without a spinner.
 *
 * `Skeleton` is one shimmering block; `SkeletonRows` is the usual list arrangement (n rows at a
 * realistic height), shown only after a short wait so a fast answer never flashes it. Both are
 * hidden from screen readers: keep a line of text (or aria-busy) that says what is loading.
 */
export function Skeleton({ className = "" }: { className?: string }) {
  return <div aria-hidden className={`anim-skeleton rounded-[var(--radius-field)] ${className}`} />;
}

export function SkeletonRows({
  rows = 6,
  rowClassName = "h-12",
  /** Wait this long before showing the rows. */
  delayMs = 250,
}: {
  rows?: number;
  rowClassName?: string;
  delayMs?: number;
}) {
  const [show, setShow] = useState(delayMs <= 0);
  useEffect(() => {
    if (delayMs <= 0) return;
    const id = window.setTimeout(() => setShow(true), delayMs);
    return () => window.clearTimeout(id);
  }, [delayMs]);
  if (!show) return null;
  return (
    <div aria-hidden role="presentation" className="space-y-2" data-testid="skeleton-rows">
      {Array.from({ length: rows }, (_, i) => (
        <div
          key={i}
          className={`anim-skeleton rounded-[var(--radius-field)] ${rowClassName}`}
          // A staggered start, so the column reads as texture, not a blinking wall.
          style={{ animationDelay: `${i * 90}ms` }}
        />
      ))}
    </div>
  );
}
