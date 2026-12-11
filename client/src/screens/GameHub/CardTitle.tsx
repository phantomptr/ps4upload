import { createElement, type ReactNode } from "react";
import type { LucideIcon } from "lucide-react";

/** A card's heading on the game's page: an icon on a soft disc and the words. */
export function CardTitle({ icon, children }: { icon: LucideIcon; children: ReactNode }) {
  return (
    <h2 className="flex min-w-0 items-center gap-3 text-[1.0625rem] font-semibold tracking-[-0.01em]">
      <span className="grid h-8 w-8 shrink-0 place-items-center rounded-full bg-[var(--color-accent-soft)] text-[var(--color-accent-bright)]">
        {createElement(icon, { size: 15, "aria-hidden": true })}
      </span>
      <span className="min-w-0">{children}</span>
    </h2>
  );
}
