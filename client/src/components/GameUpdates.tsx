import { useEffect, useState } from "react";
import { Package, Trash2 } from "lucide-react";
import { listGames, uninstall } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { findGameUpdates, type GameUpdate } from "../lib/gameUpdates";
import { track } from "../state/activity";
import { useTr } from "../state/lang";
import { Button } from "./Button";
import { Callout } from "./Callout";
import { useConfirm } from "./ConfirmDialog";

/** Clean Up › Updates of installed games: removing one puts the game back on its base version.
 *  Nothing is ticked: the person picks. Looked for once `look` goes up; nothing while there are
 *  none. */
export function GameUpdates({ addr, look, onFound }: { addr: string; look: number; onFound?: (count: number) => void }) {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [list, setList] = useState<GameUpdate[]>([]);
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [removing, setRemoving] = useState<{ done: number; total: number; bytes: number } | null>(null);
  const [said, setSaid] = useState<{ removed: number; bytes: number; failed: string[] } | null>(null);

  useEffect(() => {
    if (look === 0) return;
    let gone = false;
    listGames(addr)
      .then((games) => findGameUpdates(addr, games))
      .then(
        (found) => {
          if (gone) return;
          setList(found);
          setPicked(new Set());
          onFound?.(found.length);
        },
        () => {
          // The rest of the list is still worth showing; looking again tries this again.
          if (!gone) setList([]);
        },
      );
    return () => {
      gone = true;
    };
  }, [addr, look, onFound]);

  const chosen = list.filter((u) => picked.has(u.titleId));
  const bytes = chosen.reduce((n, u) => n + u.bytes, 0);
  if (list.length === 0 && !said) return null;

  const remove = async () => {
    const yes = await confirm({
      title: tr("cleanup_updates_confirm", { count: chosen.length }),
      body: tr("cleanup_updates_body"),
      details: chosen.map((u) => `${u.name} (${formatBytes(u.bytes)})`),
      confirmLabel: tr("cleanup_remove_size", { size: formatBytes(bytes) }),
      danger: true,
    });
    if (!yes) return;
    logAction(`cleanup: remove ${chosen.length} update(s)`);
    setSaid(null);
    const gone = new Set<string>();
    const failed: string[] = [];
    let freed = 0;
    for (const u of chosen) {
      setRemoving({ done: gone.size, total: chosen.length, bytes: freed });
      try {
        await track("uninstall", u.name, { addr, detail: u.titleId, totalBytes: u.bytes }, () => uninstall(addr, u.titleId, "patch"));
        gone.add(u.titleId);
        freed += u.bytes;
      } catch (e) {
        failed.push(`${u.name}: ${errorText(tr, e)}`);
      }
    }
    setRemoving(null);
    setList((was) => was.filter((u) => !gone.has(u.titleId)));
    setPicked(new Set());
    setSaid({ removed: gone.size, bytes: freed, failed });
  };

  return (
    <section className="surface-panel overflow-hidden" aria-label={tr("cleanup_updates_title")}>
      {dialog}
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--color-border)] p-3 sm:p-4">
        <div className="min-w-0">
          <h2 className="flex items-center gap-2 text-base font-semibold">
            <Package className="h-4 w-4" aria-hidden />
            {tr("cleanup_updates_title")}
            <span className="text-sm font-normal text-[var(--color-muted)]">
              {`${list.length} · ${formatBytes(list.reduce((n, u) => n + u.bytes, 0))}`}
            </span>
          </h2>
          <p className="mt-0.5 text-xs text-[var(--color-muted)]">
            {tr("cleanup_updates_hint")} {tr("np_untested")}
          </p>
        </div>
        <Button
          size="sm"
          variant="danger"
          leftIcon={<Trash2 size={14} aria-hidden />}
          disabled={chosen.length === 0}
          loading={removing !== null}
          onClick={() => void remove()}
        >
          {removing
            ? tr("cleanup_removing", { done: removing.done, total: removing.total })
            : tr("cleanup_remove_size", { size: formatBytes(bytes) })}
        </Button>
      </header>
      {said && (
        <div className="p-3">
          <Callout
            tone={said.failed.length > 0 ? "warn" : "success"}
            title={tr("cleanup_removed", { n: said.removed, size: formatBytes(said.bytes) })}
            onDismiss={() => setSaid(null)}
          >
            {said.failed.length > 0 && said.failed.join("\n")}
          </Callout>
        </div>
      )}
      <ul className="divide-y divide-[var(--color-border)]">
        {list.map((u) => (
          <li key={u.titleId}>
            <label className="flex cursor-pointer items-center gap-3 px-3 py-2 sm:px-4">
              <input
                type="checkbox"
                className="h-4 w-4 shrink-0 accent-[var(--color-accent)]"
                checked={picked.has(u.titleId)}
                disabled={removing !== null}
                onChange={() =>
                  setPicked((was) => {
                    const next = new Set(was);
                    if (!next.delete(u.titleId)) next.add(u.titleId);
                    return next;
                  })
                }
              />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium" dir="auto">
                  {u.name}
                </span>
                <span className="block truncate text-xs text-[var(--color-muted)]">
                  <span className="font-mono" dir="ltr">
                    {u.titleId}
                  </span>
                  {u.version && ` · ${tr("library_version", { version: u.version })}`}
                </span>
              </span>
              <span className="shrink-0 text-sm tabular-nums">{formatBytes(u.bytes)}</span>
            </label>
          </li>
        ))}
      </ul>
    </section>
  );
}
