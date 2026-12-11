import { createElement, type ReactNode } from "react";
import { ArrowLeft, type LucideIcon } from "lucide-react";
import { Button } from "./Button";

/** A view Files opens over its listing (search, what takes space): what it is, and the way back
 *  to the folder. */
export function FilesViewFrame({
  icon,
  title,
  description,
  backLabel,
  onBack,
  children,
}: {
  icon: LucideIcon;
  title: string;
  description: string;
  backLabel: string;
  onBack: () => void;
  children: ReactNode;
}) {
  return (
    <section className="flex min-w-0 flex-col gap-3" data-testid="files-view">
      <div className="flex items-start gap-2">
        <Button
          variant="secondary"
          size="sm"
          leftIcon={<ArrowLeft size={12} className="rtl:rotate-180" aria-hidden />}
          onClick={onBack}
          title={backLabel}
          className="shrink-0"
        >
          {backLabel}
        </Button>
        <div className="min-w-0 flex-1">
          <h2 className="flex items-center gap-1.5 text-sm font-semibold">
            {createElement(icon, { size: 14, "aria-hidden": true, className: "shrink-0 text-[var(--color-accent-bright)]" })}
            <span className="min-w-0">{title}</span>
          </h2>
          <p className="mt-0.5 text-xs text-[var(--color-muted)]">{description}</p>
        </div>
      </div>
      {children}
    </section>
  );
}
