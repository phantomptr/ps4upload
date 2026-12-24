import { useId, useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight } from "lucide-react";

import { Badge, Button } from "../../components";
import { useTr } from "../../state/lang";

/** One line of a PS4's card: what it is, how it stands, and the one button that goes with it. */
export function ReachRow({
  icon,
  label,
  value,
  inUse = false,
  note,
  control,
  children,
  childrenId,
  testId,
}: {
  icon: ReactNode;
  label: string;
  value?: ReactNode;
  /** The way the app reaches it now. */
  inUse?: boolean;
  note?: ReactNode;
  control?: ReactNode;
  children?: ReactNode;
  childrenId?: string;
  testId: string;
}) {
  const tr = useTr();
  return (
    <li className="py-2.5" data-testid={testId}>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <span className="grid h-8 w-8 shrink-0 place-items-center rounded-full bg-[var(--color-surface-3)] text-[var(--color-muted)]" aria-hidden>
          {icon}
        </span>
        <div className="min-w-0 flex-1 basis-28">
          <div className="text-xs font-medium text-[var(--color-muted)]">{label}</div>
          {value ? (
            <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm [&>*]:min-w-0 [&>*]:break-words">
              {typeof value === "string" ? <span>{value}</span> : value}
              {inUse && (
                <Badge tone="good" dot>
                  {tr("cs_reach_in_use")}
                </Badge>
              )}
            </div>
          ) : null}
        </div>
        {control ? <div className="ms-auto flex shrink-0 flex-wrap items-center gap-2">{control}</div> : null}
      </div>
      {note ? <div className="mt-1 ps-11 text-xs text-[var(--color-muted)]">{note}</div> : null}
      {children ? (
        <div id={childrenId} className="mt-3 flex flex-col gap-4 ps-0 sm:ps-11">
          {children}
        </div>
      ) : null}
    </li>
  );
}

/** A line whose button opens the rest of it below: "Set up" while there is nothing yet, "Details"
 *  after, or a word of its own. */
export function FoldRow({
  isSetUp = true,
  action,
  children,
  ...row
}: Omit<Parameters<typeof ReachRow>[0], "control" | "childrenId"> & {
  isSetUp?: boolean;
  /** The button's words, in place of Set up / Details. */
  action?: string;
}) {
  const tr = useTr();
  const [open, setOpen] = useState(false);
  const id = useId();
  const words = action ?? tr(isSetUp ? "cs_reach_ts_details" : "cs_reach_ts_set_up");
  return (
    <ReachRow
      {...row}
      childrenId={id}
      control={
        <Button
          size="sm"
          variant="ghost"
          aria-expanded={open}
          aria-controls={open ? id : undefined}
          // "Details" alone says nothing in a list of a screen reader's buttons.
          aria-label={`${words}: ${row.label}`}
          rightIcon={open ? <ChevronDown size={12} aria-hidden /> : <ChevronRight size={12} className="rtl:rotate-180" aria-hidden />}
          onClick={() => setOpen((v) => !v)}
          data-testid={`${row.testId}-toggle`}
        >
          {words}
        </Button>
      }
    >
      {open ? children : null}
    </ReachRow>
  );
}
