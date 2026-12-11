/** How far the setup is, as a bar. */
export function SetupBar({ done, total, color }: { done: number; total: number; color: string }) {
  return (
    <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-[var(--color-surface-3)]" aria-hidden>
      <div
        className="h-full rounded-full transition-[width] duration-500"
        style={{ width: `${(done / total) * 100}%`, backgroundColor: color }}
      />
    </div>
  );
}
