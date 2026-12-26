// The settings backups the app keeps by itself (lib/settingsBackup): the engine's copies and every
// app's copy on the PS4 on show. Restoring asks first, keeps a copy of the settings it replaces (or
// says it could not), then reloads: the running stores would otherwise write their in-memory state
// back over what was restored.

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { ChevronDown, History, HardDrive, Monitor, RotateCcw, Save } from "lucide-react";

import { errorText } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { useFormatDate } from "../../lib/formatDate";
import { syncId } from "../../lib/meshShare";
import {
  applyBundle,
  backupBeforeChange,
  buildBundle,
  getEngineBackup,
  listConsoleBackups,
  listEngineBackups,
  saveConsoleBackup,
  saveEngineBackup,
  type BackupEntry,
  type Bundle,
  type ConsoleBackup,
} from "../../lib/settingsBackup";
import { logAction } from "../../lib/appLog";
import { backupLabel } from "../../layout/useMeshSync";
import { useConsolesStore } from "../../state/consoles";
import { useTr, type Translator } from "../../state/lang";
import { useMesh } from "../../state/mesh";
import { isOwnConsole, ownIn, useOwnConsoles } from "../../state/ownConsoles";
import { pushNotice } from "../../state/toasts";
import { useWorkRunning } from "../../state/workRunning";
import { Button } from "../Button";
import { useConfirm } from "../ConfirmDialog";
import { BACKUP_ROWS_SHOWN, groupBackups, type BackupDeviceGroup } from "./backupGroups";

function reasonText(tr: Translator, r: string): string {
  switch (r) {
    case "daily":
      return tr("backup_reason_daily");
    case "before-sync":
      return tr("backup_reason_before_sync");
    case "before-restore":
      return tr("backup_reason_before_restore");
    default:
      return tr("backup_reason_manual");
  }
}

export function SettingsBackups() {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const addr = useConsolesStore((s) => s.selected);
  // Only on a PS4 nobody else uses: whoever uses it could read them.
  const own = useOwnConsoles((s) => ownIn(s.own, addr));
  const consoleOk = useMesh(addr).supported === true && own;
  const working = useWorkRunning();
  const when = useFormatDate();
  const [local, setLocal] = useState<BackupEntry[] | null>(null);
  const [onConsole, setOnConsole] = useState<ConsoleBackup[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [me] = useState(syncId);
  const seq = useRef(0);

  // Only reads: an error from an action stays on screen until the next action.
  const load = useCallback(async () => {
    const mine = ++seq.current;
    const [l, c] = await Promise.all([
      listEngineBackups().catch((e: unknown) => {
        if (mine === seq.current) setError(errorText(tr, e));
        return null;
      }),
      consoleOk && addr ? listConsoleBackups(addr).catch(() => null) : Promise.resolve(null),
    ]);
    if (mine !== seq.current) return;
    setLocal(l);
    setOnConsole(c);
  }, [consoleOk, addr, tr]);

  useEffect(() => {
    void load();
  }, [load]);

  const backUpNow = async () => {
    setBusy(true);
    setError(null);
    try {
      const label = await backupLabel();
      const b = buildBundle("manual", label);
      await saveEngineBackup(b);
      if (consoleOk && addr) await saveConsoleBackup(addr, me, label, b, () => isOwnConsole(addr));
      logAction("settings backed up");
      pushNotice("success", tr("backup_kept"));
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
    await load();
  };

  const restore = async (get: () => Promise<Bundle>, what: string) => {
    const ok = await confirm({
      title: tr("backup_restore_title"),
      body: tr("backup_restore_body", { label: what }),
      confirmLabel: tr("backup_restore"),
    });
    if (!ok) return;
    // The restore reloads the window, as the top bar's Reload does: the same question first.
    if (working) {
      const go = await confirm({
        title: tr("topbar_reload_confirm_title"),
        body: tr("topbar_reload_confirm_body"),
        confirmLabel: tr("backup_restore"),
        danger: true,
      });
      if (!go) return;
    }
    setBusy(true);
    setError(null);
    try {
      const bundle = await get();
      try {
        await backupBeforeChange("before-restore", await backupLabel());
      } catch (e) {
        const go = await confirm({
          title: tr("backup_no_copy_title"),
          body: tr("backup_no_copy_body", { reason: errorText(tr, e) }),
          confirmLabel: tr("backup_restore_anyway"),
          danger: true,
        });
        if (!go) return;
      }
      applyBundle(bundle);
      logAction("settings restored from a backup the app kept");
      // Reload at once: the stores in memory would write their state back over the restore.
      window.location.reload();
    } catch (e) {
      setError(errorText(tr, e));
    } finally {
      setBusy(false);
    }
  };

  const engineGroups = groupBackups(
    (local ?? []).map((b) => ({
      device: b.device || tr("backup_device_unnamed"),
      at: b.at,
      sig: `${b.reason}|${b.keys}|${b.bytes}`,
      item: b,
    })),
  );
  const consoleGroups = groupBackups(
    (onConsole ?? []).map((c) => ({
      device: c.name || tr("mesh_another_device"),
      at: c.at,
      sig: `${c.app === me}|${c.keys}|${JSON.stringify(c.bundle.local_storage).length}`,
      item: c,
    })),
  );

  return (
    <div className="space-y-3 text-sm">
      {dialog}
      <p className="text-xs text-[var(--color-muted)]">
        {tr("backup_auto_hint_v3")}
      </p>
      <Button size="sm" variant="secondary" loading={busy} leftIcon={<Save size={12} />} onClick={() => void backUpNow()}>
        {tr("backup_now")}
      </Button>

      <BackupSection
        testId="backups-engine"
        icon={<Monitor size={12} aria-hidden />}
        title={tr("backup_on_engine")}
        groups={list(engineGroups, local)}
        busy={busy}
        when={when}
        detail={(b) => (
          <>
            {reasonText(tr, b.reason)} · {tr("backup_keys", { count: b.keys })} · {formatBytes(b.bytes)}
          </>
        )}
        onRestore={(b, device) => void restore(() => getEngineBackup(b.id), `${device}, ${when(b.at)}`)}
      />

      {consoleOk && (
        <BackupSection
          testId="backups-console"
          icon={<HardDrive size={12} aria-hidden />}
          title={tr("backup_on_console")}
          groups={list(consoleGroups, onConsole)}
          busy={busy}
          when={when}
          detail={(c) => (
            <>
              {c.app === me && (
                <span className="text-[var(--color-accent-bright)]">{tr("drive_you")} · </span>
              )}
              {tr("backup_keys", { count: c.keys })}
              {c.bundle.meta?.dropped?.length
                ? ` · ${tr("backup_trimmed", { count: c.bundle.meta.dropped.length })}`
                : ""}
            </>
          )}
          onRestore={(c, device) => void restore(() => Promise.resolve(c.bundle), `${device}, ${when(c.at)}`)}
        />
      )}
      {error && <p className="text-xs text-[var(--color-bad)]">{error}</p>}
    </div>
  );
}

/** null while loading (nothing shown), [] once known to be empty. */
function list<T>(groups: BackupDeviceGroup<T>[], raw: unknown[] | null): BackupDeviceGroup<T>[] | null {
  return raw === null ? null : groups;
}

/** One list of copies: the newest few rows, grouped under the device that made them, and
 *  "Show all" for the rest. A row that stands for several look-alike copies says how many;
 *  its Restore uses the newest, and its ×N badge unfolds the others, each with its own Restore
 *  (look-alike is not identical, so every copy must stay restorable). */
function BackupSection<T>({
  testId,
  icon,
  title,
  groups,
  busy,
  when,
  detail,
  onRestore,
}: {
  testId: string;
  icon: ReactNode;
  title: string;
  groups: BackupDeviceGroup<T>[] | null;
  busy: boolean;
  when: (ms: number) => string;
  detail: (item: T) => ReactNode;
  onRestore: (item: T, device: string) => void;
}) {
  const tr = useTr();
  const [all, setAll] = useState(false);
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(() => new Set());
  const toggleRow = (key: string) =>
    setUnfolded((prev) => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  const short = when;
  const rowCount = (groups ?? []).reduce((n, g) => n + g.rows.length, 0);
  const max = all ? Infinity : BACKUP_ROWS_SHOWN;
  const shown = (groups ?? [])
    .map((g, i, every) => {
      const before = every.slice(0, i).reduce((n, x) => n + x.rows.length, 0);
      return { ...g, rows: g.rows.slice(0, Math.max(0, max - before)) };
    })
    .filter((g) => g.rows.length > 0);
  return (
    <section className="space-y-1" data-testid={testId}>
      <p className="flex items-center gap-1.5 text-xs font-medium">
        {icon}
        {title}
      </p>
      {groups?.length === 0 && (
        <p className="text-xs text-[var(--color-muted)]">{tr("backup_none")}</p>
      )}
      {shown.length > 0 && (
        <div className="divide-y divide-[var(--color-border)] rounded-[var(--radius-input,0.5rem)] border border-[var(--color-border)]">
          {shown.map((g) => (
            <div key={g.device}>
              <p className="flex items-center gap-1.5 truncate px-3 pt-1.5 text-[11px] font-medium text-[var(--color-muted)]">
                {g.device}
              </p>
              <ul>
                {g.rows.map((r) => {
                  const key = `${g.device}|${r.newest.at}|${r.newest.sig}`;
                  const open = unfolded.has(key);
                  const restoreButton = (item: T) => (
                    <Button
                      size="sm"
                      variant="secondary"
                      className="shrink-0"
                      disabled={busy}
                      leftIcon={<RotateCcw size={12} />}
                      aria-label={tr("backup_restore")}
                      onClick={() => onRestore(item, g.device)}
                    >
                      {/* Icon-only on a phone: the label would squeeze the date out. */}
                      <span className="max-sm:hidden">{tr("backup_restore")}</span>
                    </Button>
                  );
                  return (
                    <li key={key} data-testid="backup-row">
                      <div className="flex items-center gap-2 px-3 py-1.5">
                        <History size={12} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
                        <div className="min-w-0 flex-1 text-xs">
                          <p className="flex min-w-0 items-center gap-1.5">
                            <span className="truncate">{short(r.newest.at)}</span>
                            {r.count > 1 && (
                              <button
                                type="button"
                                data-testid="backup-alike-toggle"
                                aria-expanded={open}
                                onClick={() => toggleRow(key)}
                                className="inline-flex shrink-0 items-center gap-0.5 rounded-full border border-[var(--color-border)] px-1.5 text-[10px] text-[var(--color-muted)] hover:bg-[var(--color-surface-3)] hover:text-[var(--color-text)] max-md:min-h-6"
                                title={tr("backup_alike_toggle", { count: r.count, since: when(r.oldestAt) })}
                              >
                                ×{r.count}
                                <ChevronDown
                                  size={10}
                                  aria-hidden
                                  className={open ? "rotate-180 transition-transform" : "transition-transform"}
                                />
                              </button>
                            )}
                          </p>
                          <p className="truncate text-[var(--color-muted)]">{detail(r.newest.item)}</p>
                        </div>
                        {restoreButton(r.newest.item)}
                      </div>
                      {open && (
                        <ul className="border-t border-[var(--color-border)] bg-[var(--color-surface-2)]">
                          {r.copies.slice(1).map((c) => (
                            <li
                              key={`${c.at}|${c.sig}`}
                              data-testid="backup-copy"
                              className="flex items-center gap-2 py-1 pe-3 ps-8"
                            >
                              <div className="min-w-0 flex-1 text-xs">
                                <p className="truncate">{short(c.at)}</p>
                                <p className="truncate text-[var(--color-muted)]">{detail(c.item)}</p>
                              </div>
                              {restoreButton(c.item)}
                            </li>
                          ))}
                        </ul>
                      )}
                    </li>
                  );
                })}
              </ul>
            </div>
          ))}
        </div>
      )}
      {rowCount > BACKUP_ROWS_SHOWN && (
        <Button size="sm" variant="ghost" onClick={() => setAll((v) => !v)}>
          {all
            ? tr("backup_show_fewer")
            : tr("backup_show_all", { count: rowCount })}
        </Button>
      )}
    </section>
  );
}
