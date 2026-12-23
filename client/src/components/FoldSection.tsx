import { useState, type ReactNode } from "react";
import { ChevronRight } from "lucide-react";
import clsx from "clsx";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";

/**
 * A section that folds to its heading line, for ways of doing something that most visits do not
 * need (Upload & Install's "Already on the PS4"). The heading line still says what is inside
 * (`summary`), and whether it is open is remembered per section on this device.
 */
export function FoldSection({
  id,
  title,
  summary,
  children,
}: {
  /** Unique per section: the remembered open state's key and the heading's id. */
  id: string;
  title: string;
  /** What is inside, shown beside the title while folded. */
  summary?: ReactNode;
  children: ReactNode;
}) {
  const key = `ps4upload.fold.${id}`;
  const [open, setOpen] = useState(() => safeGetItem(key) === "1");
  const toggle = () => {
    safeSetItem(key, open ? "0" : "1");
    setOpen(!open);
  };
  return (
    <section aria-labelledby={`${id}-heading`} data-testid={`fold-${id}`}>
      <h2 id={`${id}-heading`} className="text-base font-semibold">
        <button
          type="button"
          aria-expanded={open}
          onClick={toggle}
          className="flex w-full items-center gap-2 rounded-md py-1 text-start focus-visible:outline focus-visible:outline-2 focus-visible:outline-[var(--color-accent)]"
        >
          <ChevronRight
            size={16}
            aria-hidden
            className={clsx(
              "shrink-0 text-[var(--color-muted)] transition-transform",
              open ? "rotate-90" : "rtl:rotate-180",
            )}
          />
          <span className="min-w-0 flex-1 sm:flex sm:items-baseline sm:gap-2">
            <span className="block sm:max-w-full sm:shrink-0">{title}</span>
            {!open && summary != null && (
              <span className="block min-w-0 text-sm font-normal text-[var(--color-muted)] max-sm:line-clamp-2 sm:truncate">
                <span className="max-sm:hidden">· </span>
                {summary}
              </span>
            )}
          </span>
        </button>
      </h2>
      {open && <div className="mt-3 grid gap-4">{children}</div>}
    </section>
  );
}
