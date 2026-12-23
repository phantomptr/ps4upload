import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useNavigate } from "react-router";
import { ChevronDown, ChevronRight, ChevronUp, Pencil, Plus, Trash2 } from "lucide-react";
import { Button } from "../components/Button";
import { ConsoleNameEditor } from "../components/ConsoleNameEditor";
import { Dialog } from "../components/Dialog";
import { hostOf } from "../lib/addr";
import { useRemoveConsole } from "../lib/useRemoveConsole";
import { useConsolesStore } from "../state/consoles";
import { useTr } from "../state/lang";
import { ConsoleAvatar, listedName, useConsoleNow } from "./ConsoleAvatar";

/** What the PS4 is doing, in words, after its address. */
function NowLine({ addr }: { addr: string }) {
  const { text } = useConsoleNow(addr);
  return (
    <div className="text-xs break-words text-[var(--color-muted)]">
      <bdi dir="ltr">{hostOf(addr)}</bdi>
      {` · ${text}`}
    </div>
  );
}

const arrow =
  "grid h-8 w-8 place-items-center rounded-full text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)] disabled:cursor-not-allowed disabled:opacity-30";
const action =
  "inline-flex min-h-9 shrink-0 items-center gap-1.5 rounded-full px-2.5 text-xs font-medium text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)]";

/** Manage PS4s: the order of the list (every list of PS4s follows it), each one's name (renamed in
 *  place), taking one off the list, and a way to each one's card on Connection. */
export function ManageConsolesModal({ onClose }: { onClose: () => void }) {
  const tr = useTr();
  const navigate = useNavigate();
  const consoles = useConsolesStore((s) => s.consoles);
  const selected = useConsolesStore((s) => s.selected);
  const move = useConsolesStore((s) => s.move);
  const rename = useConsolesStore((s) => s.rename);
  const { askRemove, dialog } = useRemoveConsole();
  const [renaming, setRenaming] = useState<string | null>(null);
  // Focus goes back to the row's Rename button when the field closes.
  const listRef = useRef<HTMLUListElement | null>(null);
  const refocus = useRef<string | null>(null);
  useEffect(() => {
    if (renaming || !refocus.current) return;
    const addr = refocus.current;
    refocus.current = null;
    listRef.current?.querySelector<HTMLElement>(`[data-rename-for="${CSS.escape(addr)}"]`)?.focus();
  }, [renaming]);
  const endRename = (addr: string, name?: string) => {
    if (name !== undefined) rename(addr, name);
    refocus.current = addr;
    setRenaming(null);
  };
  const go = (to: string) => {
    onClose();
    void navigate(to);
  };

  return (
    <Dialog
      title={tr("console_card_manage")}
      onClose={onClose}
      footer={
        <Button variant="primary" leftIcon={<Plus size={14} aria-hidden />} onClick={() => go("/connection?add=1")}>
          {tr("console_card_add")}
        </Button>
      }
    >
      <ul className="space-y-2" ref={listRef} data-testid="roster-manage-modal">
        {consoles.map((c, index) => {
          const name = listedName(c, tr);
          return (
            <li
              key={c.addr}
              data-manage-console={c.addr}
              className={`rounded-[var(--radius-field)] border p-2.5 ${c.addr === selected ? "border-[var(--color-accent)]" : "border-[var(--color-border)]"}`}
            >
              <div className="flex items-center gap-2.5">
                <ConsoleAvatar addr={c.addr} name={name} size={36} />
                <div className="min-w-0 flex-1">
                  {renaming === c.addr ? (
                    <ConsoleNameEditor
                      name={c.name ?? ""}
                      fallback={listedName({ addr: c.addr }, tr)}
                      onSave={(n) => endRename(c.addr, n)}
                      onCancel={() => endRename(c.addr)}
                      className="max-w-full"
                      testId="roster-rename-editor"
                    />
                  ) : (
                    <div dir="auto" className="truncate text-sm font-medium rtl:[text-align:right]" data-testid="roster-name">
                      {name}
                    </div>
                  )}
                  <NowLine addr={c.addr} />
                </div>
                {consoles.length > 1 && (
                  <div className="flex shrink-0">
                    <button
                      type="button"
                      disabled={index === 0}
                      onClick={() => move(index, index - 1)}
                      aria-label={tr("nav_move_up_item", { name })}
                      title={tr("roster_move_up")}
                      className={arrow}
                    >
                      <ChevronUp size={16} aria-hidden />
                    </button>
                    <button
                      type="button"
                      disabled={index === consoles.length - 1}
                      onClick={() => move(index, index + 1)}
                      aria-label={tr("nav_move_down_item", { name })}
                      title={tr("roster_move_down")}
                      className={arrow}
                    >
                      <ChevronDown size={16} aria-hidden />
                    </button>
                  </div>
                )}
              </div>
              {renaming !== c.addr && (
                <div className="mt-1.5 flex flex-wrap items-center gap-x-1">
                  <button
                    type="button"
                    onClick={() => setRenaming(c.addr)}
                    aria-label={tr("rename_name", { name })}
                    data-rename-for={c.addr}
                    data-testid="roster-rename"
                    className={action}
                  >
                    <Pencil size={13} aria-hidden className="max-sm:hidden" />
                    {tr("rename")}
                  </button>
                  <button
                    type="button"
                    onClick={() => void askRemove({ addr: c.addr, name })}
                    aria-label={`${tr("remove")}: ${name}`}
                    data-testid="roster-remove"
                    className={action}
                  >
                    <Trash2 size={13} aria-hidden className="max-sm:hidden" />
                    {tr("remove")}
                  </button>
                  <button
                    type="button"
                    onClick={() => go(`/connection?console=${encodeURIComponent(c.addr)}`)}
                    aria-label={`${tr("files_open")}: ${name}`}
                    data-testid="roster-open-card"
                    className={`${action} ms-auto !text-[var(--color-accent-bright)]`}
                  >
                    {tr("files_open")}
                    <ChevronRight size={13} aria-hidden className="rtl:rotate-180" />
                  </button>
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {dialog && createPortal(dialog, document.body)}
    </Dialog>
  );
}
