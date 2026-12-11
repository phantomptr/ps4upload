/** ⑤ Queue: several games made one after another. Shown once there is one. */
import { useState } from "react";
import { useNavigate } from "react-router";
import { ArrowDown, ArrowUp, PackagePlus, RotateCcw, Send, SlidersHorizontal, Square, X } from "lucide-react";
import { Button, Card, Input, SegmentedControl, Select, Toggle } from "../../components";
import { nameOf, type QueueGame } from "../../lib/workshopQueue";
import { useConsolesStore } from "../../state/consoles";
import { useTr } from "../../state/lang";
import { usePackageBuilds } from "../../state/packageBuilds";
import { useWorkshopQueue } from "../../state/workshopQueue";

export function QueueCard({ onInstall }: { onInstall: (path: string) => void }) {
  const tr = useTr();
  const navigate = useNavigate();
  const q = useWorkshopQueue();
  const builds = usePackageBuilds((s) => s.byId);
  const [editing, setEditing] = useState<string | null>(null);
  if (q.items.length === 0) return null;
  const pending = q.items.filter((i) => i.status === "pending").length;
  const send = tr("nav_install");
  const words: Record<QueueGame["status"], string> = {
    pending: tr("cq_pending"),
    running: tr("cq_running"),
    done: tr("cq_done"),
    failed: tr("cq_failed"),
    cancelled: tr("cq_cancelled"),
  };
  const icon = "rounded-full p-1.5 text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] disabled:opacity-30";
  return (
    <Card
      title={tr("cq_title_v2")}
      actions={
        <>
          {q.running ? (
            <Button size="sm" onClick={q.stop}>
              {tr("cq_stop")}
            </Button>
          ) : (
            pending > 0 && (
              <Button size="sm" variant="primary" onClick={q.start} data-testid="cq-start">
                {tr("cq_start", { count: pending })}
              </Button>
            )
          )}
          {q.items.some((i) => i.status !== "pending" && i.status !== "running") && (
            <Button size="sm" variant="ghost" onClick={q.clearFinished}>
              {tr("cq_clear")}
            </Button>
          )}
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-xs text-[var(--color-muted)]">
          {tr("cq_about")} {tr("cq_then_send", { send })}
        </p>
        {q.running ? (
          <p className="text-xs text-[var(--color-muted)]">{tr("cq_page_close_note")}</p>
        ) : (
          q.stoppedByClose &&
          pending > 0 && (
            <p className="text-xs text-[var(--color-warn)]" role="status">
              {tr("cq_stopped_by_close")}
            </p>
          )
        )}
        <ul className="divide-y divide-[var(--color-border)] rounded-[var(--radius-card)] border border-[var(--glass-edge)]" data-testid="workshop-queue">
          {q.items.map((i, at) => {
            const b = i.buildId ? builds[i.buildId] : undefined;
            const pct = i.status === "running" && b?.state === "running" ? ` ${Math.round(b.progress * 100)}%` : "";
            return (
              <li key={i.id} className="flex flex-col">
                <div className="flex flex-wrap items-center gap-2 px-3 py-2 text-sm">
                  <div className="min-w-0 flex-1 basis-[12rem]">
                    <div className="flex min-w-0 items-center gap-1.5">
                      <span className="truncate font-medium" title={i.source} dir="auto">
                        {nameOf(i.source)}
                      </span>
                      <span className="shrink-0 rounded bg-[var(--color-surface-3)] px-1.5 py-px font-mono text-[0.625rem] text-[var(--color-muted)]">
                        {i.make === "folder" ? tr("cq_ext_folder") : ".pkg"}
                      </span>
                    </div>
                    <p className={`truncate text-xs ${i.status === "failed" ? "text-[var(--color-bad)]" : "text-[var(--color-muted)]"}`} title={i.error ?? i.output}>
                      {words[i.status]}
                      {pct}
                      {i.error ? `: ${i.error}` : i.output ? `: ${i.output}` : ""}
                    </p>
                  </div>
                  {i.status === "done" && i.make === "pkg" && i.output && (
                    <Button size="sm" leftIcon={<PackagePlus size={13} aria-hidden />} onClick={() => onInstall(i.output!)}>
                      {tr("library_install")}
                    </Button>
                  )}
                  {i.status === "pending" && (
                    <>
                      <button type="button" className={icon} aria-label={tr("cq_options")} title={tr("cq_options")} aria-expanded={editing === i.id} onClick={() => setEditing(editing === i.id ? null : i.id)}>
                        <SlidersHorizontal size={14} aria-hidden />
                      </button>
                      <button type="button" className={icon} disabled={at === 0} aria-label={tr("queue_move_up")} onClick={() => q.move(i.id, -1)}>
                        <ArrowUp size={14} aria-hidden />
                      </button>
                      <button type="button" className={icon} disabled={at === q.items.length - 1} aria-label={tr("queue_move_down")} onClick={() => q.move(i.id, 1)}>
                        <ArrowDown size={14} aria-hidden />
                      </button>
                    </>
                  )}
                  {(i.status === "failed" || i.status === "cancelled") && (
                    <button type="button" className={icon} aria-label={tr("retry")} title={tr("retry")} onClick={() => q.retry(i.id)}>
                      <RotateCcw size={14} aria-hidden />
                    </button>
                  )}
                  {i.status === "running" ? (
                    <button type="button" className={icon} aria-label={tr("activity_stop")} title={tr("activity_stop")} onClick={() => q.cancel(i.id)}>
                      <Square size={14} aria-hidden />
                    </button>
                  ) : (
                    <button type="button" className={icon} aria-label={tr("queue_remove")} title={tr("queue_remove")} onClick={() => q.remove(i.id)}>
                      <X size={14} aria-hidden />
                    </button>
                  )}
                </div>
                {editing === i.id && i.status === "pending" && <Choices game={i} />}
              </li>
            );
          })}
        </ul>
        {q.items.some((i) => i.status === "done" && i.installOn) && (
          <div>
            <Button size="sm" leftIcon={<Send size={14} aria-hidden />} onClick={() => void navigate("/send")}>
              {tr("cq_open_send", { send })}
            </Button>
          </div>
        )}
      </div>
    </Card>
  );
}

/** A waiting game's own choices. */
function Choices({ game }: { game: QueueGame }) {
  const tr = useTr();
  const update = useWorkshopQueue((s) => s.update);
  const consoles = useConsolesStore((s) => s.consoles);
  return (
    <div className="flex flex-col gap-3 border-t border-[var(--color-border)] px-3 py-3">
      <SegmentedControl
        ariaLabel={tr("fpkg.card.make")}
        value={game.make}
        onChange={(v) => update(game.id, { make: v === "folder" ? "folder" : "pkg" })}
        segments={[
          { value: "pkg", label: tr("fpkg.make.ps4_pkg_title_v2") },
          { value: "folder", label: tr("fpkg.make.folder_title") },
        ]}
      />
      <Input block label={tr("mkpkg_output_dir_label")} hint={tr("mkpkg_output_dir_hint")} value={game.outputDir} onChange={(e) => update(game.id, { outputDir: e.target.value })} dir="ltr" spellCheck={false} autoComplete="off" />
      {game.make === "pkg" && consoles.length > 0 && (
        <Select
          label={tr("cq_after")}
          value={game.installOn}
          onChange={(e) => update(game.id, { installOn: e.target.value })}
          options={[
            { value: "", label: tr("cq_then_keep") },
            ...consoles.map((c) => ({ value: c.addr, label: `${tr("library_install")}: ${c.name || c.addr}` })),
          ]}
        />
      )}
      <Toggle checked={game.gentle} onChange={(gentle) => update(game.id, { gentle })} label={tr("mkpkg_gentle")} hint={tr("mkpkg_gentle_hint")} />
    </div>
  );
}
