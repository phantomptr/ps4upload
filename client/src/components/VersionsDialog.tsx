import { useEffect, useRef, useState } from "react";
import { ArchiveRestore, FolderOpen, Loader2, Pencil, Trash2 } from "lucide-react";
import { deleteSaveBackup, fetchServerSave, listSaveBackups, listServerSaves, nameSaveBackup, type SaveVersion, type ServerSaveVersion } from "../api/engine";
import { Button } from "./Button";
import { useConfirm, usePrompt } from "./ConfirmDialog";
import { Dialog } from "./Dialog";
import { ErrorCard } from "./ErrorCard";
import { MomentPicture, MomentWords } from "./SaveMoment";
import { stampToDate } from "../lib/autoBackup";
import { logAction } from "../lib/appLog";
import { errorText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { madeOnLabel, type MadeOn } from "../lib/saves";
import { useConsolesStore } from "../state/consoles";
import { useLangStore, useTr } from "../state/lang";
import { formatDate } from "../lib/formatDate";

/** The backups of one game in the engine's backup folder, newest first; one can be put back. */
export function VersionsDialog({
  titleId,
  name,
  onRestore,
  onOtherFolder,
  onClose,
}: {
  titleId: string;
  name: string;
  /** Put this backup back (the restore asks first, and says so when another PS4 made it). Left out
   *  while no PS4 answers. */
  onRestore?: (folder: string, from: MadeOn) => void;
  /** Put back one that is not listed: kept in another folder. */
  onOtherFolder?: () => void;
  onClose: () => void;
}) {
  const tr = useTr();
  const lang = useLangStore((s) => s.lang);
  const consoles = useConsolesStore((s) => s.consoles);
  const [list, setList] = useState<SaveVersion[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // null until the server answered (or has none set).
  const [onServer, setOnServer] = useState<ServerSaveVersion[] | null>(null);
  const [serverError, setServerError] = useState<string | null>(null);
  // The server's backup being copied here.
  const [fetching, setFetching] = useState<string | null>(null);
  const closed = useRef(false);
  useEffect(() => {
    closed.current = false;
    return () => {
      closed.current = true;
    };
  }, []);
  // Retry: asks the list again.
  const [again, setAgain] = useState(0);

  useEffect(() => {
    let gone = false;
    listSaveBackups(titleId)
      .then((r) => {
        if (!gone) setList(r.backups);
      })
      .catch((e) => {
        if (!gone) setError(errorText(tr, e));
      });
    // A server that is off never holds up the ones here.
    listServerSaves(titleId)
      .then((r) => {
        if (!gone) setOnServer(r);
      })
      .catch((e) => {
        if (gone) return;
        setServerError(errorText(tr, e));
        setOnServer([]);
      });
    return () => {
      gone = true;
    };
  }, [titleId, tr, again]);

  // Only what is not here as well: a copy here is named as on the server.
  const names = new Set((list ?? []).map((v) => v.folder.split(/[\\/]/).pop()));
  const elsewhere = list ? (onServer ?? []).filter((v) => !names.has(v.version) && !names.has(`${v.version}-from-server`)) : [];

  const restoreFromServer = async (v: ServerSaveVersion) => {
    setFetching(`${v.console}/${v.version}`);
    setServerError(null);
    try {
      const folder = await fetchServerSave(titleId, v);
      // Closed meanwhile: the copy stays in the list, and nothing is asked.
      if (!closed.current) onRestore?.(folder, v);
    } catch (e) {
      setServerError(errorText(tr, e));
    } finally {
      setFetching(null);
    }
  };

  const when = (v: { created: string }) => {
    const d = stampToDate(v.created);
    if (!d) return v.created;
    return formatDate(d, "datetime", lang);
  };

  const { confirm, dialog: confirmDialog } = useConfirm();
  const { prompt, dialog: promptDialog } = usePrompt();
  const [busy, setBusy] = useState<string | null>(null);
  const [changeError, setChangeError] = useState<string | null>(null);
  /** Does something to one backup here, then reads the list again. */
  const change = async (v: SaveVersion, what: () => Promise<void>) => {
    setBusy(v.folder);
    setChangeError(null);
    try {
      await what();
    } catch (e) {
      setChangeError(errorText(tr, e));
    } finally {
      setBusy(null);
      setAgain((n) => n + 1);
    }
  };
  const giveName = async (v: SaveVersion) => {
    const name = await prompt({
      title: tr("versions_name"),
      body: tr("versions_name_hint"),
      defaultValue: v.name ?? "",
      label: tr("name"),
      valid: () => true,
    });
    if (name === null || name.trim() === (v.name ?? "")) return;
    await change(v, () => nameSaveBackup(v.folder, name.trim()));
  };
  const remove = async (v: SaveVersion) => {
    const ok = await confirm({
      title: tr("versions_delete_title"),
      body: tr("versions_delete_body", { when: v.name ? `${when(v)} (${v.name})` : when(v) }),
      danger: true,
      confirmLabel: tr("delete"),
    });
    if (!ok) return;
    logAction("saves: delete a backup");
    await change(v, () => deleteSaveBackup(v.folder));
  };

  return (
    <Dialog title={tr("versions_title", { name })} onClose={onClose}>
      <div className="flex flex-col gap-3 text-sm">
        <p className="text-[var(--color-muted)]">{tr("versions_hint")}</p>
        <p className="text-xs text-[var(--color-muted)]">{tr("save_moment_hint")}</p>
        {error && (
          <ErrorCard
            words={error}
            onRetry={() => {
              setError(null);
              setAgain((n) => n + 1);
            }}
          />
        )}
        {/* "None" only once every place was read: it was said while the server was still being asked,
            and when it did not answer, under a row that said "Backed up 2 hours ago". */}
        {((!list && !error) || (list?.length === 0 && onServer === null)) && (
          <p className="flex items-center gap-2 text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("loading")}
          </p>
        )}
        {changeError && <ErrorCard words={changeError} onDismiss={() => setChangeError(null)} />}
        {list?.length === 0 && onServer?.length === 0 && !serverError && <p className="text-[var(--color-muted)]">{tr("versions_none")}</p>}
        {list && list.length > 0 && (
          <ul className="flex max-h-96 flex-col gap-2 overflow-y-auto">
            {list.map((v) => (
              <li
                key={v.folder}
                className="flex flex-wrap items-center justify-between gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2"
              >
                <MomentPicture folder={v.folder} moment={v.moment} when={when(v)} />
                <div className="min-w-0 flex-1 basis-40">
                  {v.name && (
                    <p className="font-medium break-words" dir="auto">
                      {v.name}
                    </p>
                  )}
                  <p className={v.name ? undefined : "font-medium"}>{when(v)}</p>
                  <MomentWords moment={v.moment} />
                  <p className="text-xs text-[var(--color-muted)]">
                    {[
                      tr(v.auto ? "versions_kind_auto" : v.beforeRestore ? "versions_kind_before_restore" : "versions_kind_manual"),
                      tr("versions_users", { n: v.users.length }),
                      formatBytes(v.bytes),
                    ].join(" · ")}
                  </p>
                  {madeOnLabel(v, consoles) && (
                    <p className="text-xs text-[var(--color-muted)]" dir="auto" data-testid="version-from">
                      {tr("versions_from", { ps4: madeOnLabel(v, consoles) })}
                    </p>
                  )}
                  <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={v.folder}>
                    {v.folder}
                  </p>
                </div>
                <div className="ms-auto flex items-center gap-1">
                  <Button
                    variant="ghost"
                    onClick={() => void giveName(v)}
                    disabled={busy !== null}
                    aria-label={tr("versions_name")}
                    title={tr("versions_name")}
                  >
                    <Pencil className="h-4 w-4" aria-hidden />
                  </Button>
                  <Button
                    variant="ghost"
                    onClick={() => void remove(v)}
                    disabled={busy !== null}
                    aria-label={tr("delete")}
                    title={tr("delete")}
                  >
                    <Trash2 className="h-4 w-4" aria-hidden />
                  </Button>
                  {onRestore && (
                    <Button onClick={() => onRestore(v.folder, v)} disabled={busy === v.folder}>
                      <ArchiveRestore className="h-4 w-4" aria-hidden />
                      {tr("versions_restore")}
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        )}
        {(elsewhere.length > 0 || serverError) && (
          <section className="flex flex-col gap-2" data-testid="versions-server">
            <h3 className="font-semibold">{tr("versions_server_title")}</h3>
            {elsewhere.length > 0 && <p className="text-xs text-[var(--color-muted)]">{tr("versions_server_hint")}</p>}
            {serverError && (
              <div role="alert" className="flex flex-wrap items-center gap-2 text-xs text-[var(--color-bad)]">
                <span className="min-w-0 flex-1 basis-40">{serverError}</span>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    setServerError(null);
                    setOnServer(null);
                    setAgain((n) => n + 1);
                  }}
                >
                  {tr("retry")}
                </Button>
              </div>
            )}
            <ul className="flex max-h-64 flex-col gap-2 overflow-y-auto">
              {elsewhere.map((v) => {
                const key = `${v.console}/${v.version}`;
                return (
                  <li
                    key={key}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2"
                  >
                    <div className="min-w-0 flex-1">
                      <p className="font-medium">{when(v)}</p>
                      <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr">
                        {v.console}
                      </p>
                    </div>
                    {onRestore && (
                      <Button onClick={() => void restoreFromServer(v)} disabled={fetching !== null}>
                        {fetching === key ? (
                          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
                        ) : (
                          <ArchiveRestore className="h-4 w-4" aria-hidden />
                        )}
                        {tr("versions_restore")}
                      </Button>
                    )}
                  </li>
                );
              })}
            </ul>
          </section>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          {onOtherFolder && (
            <Button variant="ghost" onClick={onOtherFolder} data-testid="versions-other-folder">
              <FolderOpen className="h-4 w-4" aria-hidden />
              {tr("versions_other_folder", undefined, "Restore from another folder…")}
            </Button>
          )}
          <Button onClick={onClose}>{tr("close")}</Button>
        </div>
        {confirmDialog}
        {promptDialog}
      </div>
    </Dialog>
  );
}
