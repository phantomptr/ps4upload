/**
 * Pieces the Collection and a game's page share: a game's cover, a status pill, the folders the
 * Collection watches, and the extra copies dialog.
 */
import { useEffect, useMemo, useState, type FormEvent } from "react";
import clsx from "clsx";
import { FolderPlus, Loader2, Trash2, X } from "lucide-react";
import {
  collectionCoverUrl,
  getExtras,
  removeExtras,
  type CollectionSettings,
  type Extras,
  type RemoveResult,
} from "../api/collection";
import { Badge } from "./Badge";
import { BrowseEngine } from "./BrowseEngine";
import { Button } from "./Button";
import { Card } from "./Card";
import { useConfirm } from "./ConfirmDialog";
import { Dialog } from "./Dialog";
import { ErrorCard } from "./ErrorCard";
import { Toggle } from "./Toggle";
import { logAction } from "../lib/appLog";
import { defaultPicks, pickedBytes } from "../lib/collection";
import { isDesktopApp, pickFolder } from "../lib/desktop";
import { withDetails } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { initials } from "../lib/games";
import { useTr } from "../state/lang";

export const fieldClass =
  "min-h-10 rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm placeholder:text-[var(--color-muted)]";

/** A game's picture (from a package, the PS4, or looked up online), else its initials. */
export function CollectionCover({
  titleId,
  name,
  addr,
  className,
}: {
  titleId: string;
  name: string;
  addr?: string;
  className?: string;
}) {
  const [failed, setFailed] = useState(false);
  const src = titleId ? collectionCoverUrl(titleId, addr) : "";
  useEffect(() => setFailed(false), [src]);
  const box = clsx("aspect-square overflow-hidden bg-[var(--color-surface-3)]", className);
  if (!src || failed) {
    return (
      <span
        className={clsx(box, "flex items-center justify-center text-2xl font-semibold text-[var(--color-muted)]")}
        aria-hidden
      >
        {initials(name)}
      </span>
    );
  }
  return (
    <img
      src={src}
      alt=""
      loading="lazy"
      decoding="async"
      onError={() => setFailed(true)}
      className={clsx(box, "object-cover")}
    />
  );
}

/** The folders the Collection watches, adding and removing them, and the online covers switch. */
export function CollectionFolders({
  settings,
  onChange,
  busy,
}: {
  settings: CollectionSettings;
  onChange: (next: { folders?: string[]; onlineCovers?: boolean }) => void;
  busy: boolean;
}) {
  const tr = useTr();
  const [notice, setNotice] = useState("");
  const [typed, setTyped] = useState("");
  const desktop = isDesktopApp();
  const add = (list: string[]) => {
    const next = [...settings.folders];
    for (const raw of list) {
      const f = raw.trim();
      if (f && !next.includes(f)) next.push(f);
    }
    if (next.length !== settings.folders.length) onChange({ folders: next });
  };
  const pick = async () => {
    try {
      add(await pickFolder(tr("library_pick_folder")));
    } catch (e) {
      setNotice(withDetails(tr, "dialog_failed", e));
    }
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!typed.trim()) return;
    add([typed]);
    setTyped("");
  };
  return (
    <Card title={tr("library_folders_title")}>
      <div className="flex flex-col gap-3">
        {settings.folders.length > 0 ? (
          <ul className="flex flex-wrap gap-2">
            {settings.folders.map((f) => (
              <li
                key={f}
                className="inline-flex max-w-full items-center gap-1 rounded-full bg-[var(--color-surface-3)] py-1 ps-3 pe-1 text-sm"
              >
                <span className="truncate font-mono" dir="ltr" title={f}>
                  {f}
                </span>
                <button
                  type="button"
                  className="shrink-0 rounded-full p-1.5 hover:bg-[var(--color-pill)]"
                  disabled={busy}
                  onClick={() => onChange({ folders: settings.folders.filter((x) => x !== f) })}
                  aria-label={tr("library_remove_folder", { folder: f })}
                  title={tr("library_remove_folder", { folder: f })}
                >
                  <X className="h-3.5 w-3.5" aria-hidden />
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-sm text-[var(--color-muted)]">{tr("collection_no_folders")}</p>
        )}
        {desktop ? (
          <div>
            <Button variant="primary" onClick={() => void pick()} disabled={busy}>
              <FolderPlus className="h-4 w-4" aria-hidden />
              {tr("library_add_folder")}
            </Button>
          </div>
        ) : (
          <form onSubmit={submit} className="flex flex-col gap-2 sm:flex-row sm:items-end">
            <label className="flex flex-1 flex-col gap-1 text-sm">
              <span className="text-[var(--color-muted)]">{tr("library_folder_path")}</span>
              <input
                className={clsx(fieldClass, "w-full")}
                value={typed}
                onChange={(e) => setTyped(e.target.value)}
                placeholder={tr("library_folder_placeholder")}
                autoComplete="off"
                spellCheck={false}
                dir="ltr"
              />
            </label>
            <BrowseEngine kind="folder" disabled={busy} onPick={(p) => add([p])} />
            <Button type="submit" variant="primary" disabled={!typed.trim() || busy}>
              {tr("library_add_folder")}
            </Button>
          </form>
        )}
        <Toggle
          checked={settings.onlineCovers}
          disabled={busy}
          onChange={(on) => onChange({ onlineCovers: on })}
          label={tr("collection_online_covers")}
          hint={tr("collection_online_covers_hint")}
        />
        {notice && (
          <p role="alert" className="text-sm text-[var(--color-bad)]">
            {notice}
          </p>
        )}
      </div>
    </Card>
  );
}

type Loaded =
  | { state: "loading" }
  | { state: "error"; err: unknown }
  | { state: "ready"; extras: Extras }
  | { state: "removing"; extras: Extras }
  | { state: "done"; result: RemoveResult };

/** The extra copies (of one game, with `titleId`): pick, then move them to the trash or delete
 *  them for good. The engine removes only copies it still lists as extra. */
export function ExtrasDialog({
  titleId,
  onClose,
  onRemoved,
}: {
  titleId?: string;
  onClose: () => void;
  onRemoved: () => void;
}) {
  const tr = useTr();
  const [loaded, setLoaded] = useState<Loaded>({ state: "loading" });
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [forGood, setForGood] = useState(false);
  const { confirm, dialog } = useConfirm();
  useEffect(() => {
    let gone = false;
    getExtras().then(
      (all) => {
        if (gone) return;
        const extras = titleId ? { ...all, sets: all.sets.filter((s) => s.titleId === titleId) } : all;
        setLoaded({ state: "ready", extras });
        setPicked(defaultPicks(extras.sets));
        setForGood(!extras.trash);
      },
      (err: unknown) => {
        if (!gone) setLoaded({ state: "error", err });
      },
    );
    return () => {
      gone = true;
    };
  }, [titleId]);

  const extras = loaded.state === "ready" || loaded.state === "removing" ? loaded.extras : null;
  const bytes = useMemo(() => (extras ? pickedBytes(extras.sets, picked) : 0), [extras, picked]);

  const toggle = (path: string, on: boolean) => {
    const next = new Set(picked);
    if (on) next.add(path);
    else next.delete(path);
    setPicked(next);
  };

  const remove = async () => {
    if (!extras || picked.size === 0) return;
    // Deleting for good can't be undone: say how many and how much first.
    if (
      forGood &&
      !(await confirm({
        title: tr("collection_extras_confirm_title", { count: picked.size, size: formatBytes(bytes) }),
        body: tr("collection_extras_confirm_body"),
        details: [...picked],
        danger: true,
        confirmLabel: tr("collection_extras_delete", { count: picked.size, size: formatBytes(bytes) }),
      }))
    )
      return;
    setLoaded({ state: "removing", extras });
    try {
      const result = await removeExtras([...picked], forGood);
      logAction(`collection: ${result.removed.length} extra copies ${result.mode === "delete" ? "deleted" : "moved to the trash"}`);
      setLoaded({ state: "done", result });
      if (result.removed.length) onRemoved();
    } catch (err) {
      setLoaded({ state: "error", err });
    }
  };

  return (
    <>
    <Dialog title={tr("collection_extras_title")} onClose={onClose}>
      <div className="flex max-h-[70vh] flex-col gap-3 overflow-y-auto">
        {loaded.state === "loading" && (
          <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            {tr("collection_extras_looking")}
          </p>
        )}
        {loaded.state === "error" && (
          <ErrorCard error={loaded.err} />
        )}
        {extras && extras.sets.length === 0 && (
          <p className="text-sm text-[var(--color-muted)]">{tr("collection_extras_none")}</p>
        )}
        {extras && extras.sets.length > 0 && (
          <>
            <p className="text-sm text-[var(--color-muted)]">{tr("collection_extras_intro")}</p>
            <ul className="flex flex-col gap-3">
              {extras.sets.map((s) => (
                <li key={`${s.reason}:${s.keep}`} className="flex flex-col gap-1 text-sm">
                  <span className="font-medium">
                    {s.name}{" "}
                    <Badge tone={s.reason === "same" ? "good" : "warn"}>
                      {tr(s.reason === "same" ? "collection_extra_same" : "collection_extra_older")}
                    </Badge>
                  </span>
                  <span className="truncate text-xs text-[var(--color-muted)]" dir="ltr" title={s.keep}>
                    {tr("collection_extras_kept", { file: s.keep })}
                  </span>
                  {s.extra.map((e) => (
                    <label key={e.path} className="flex items-start gap-2">
                      <input
                        type="checkbox"
                        className="mt-0.5 h-4 w-4 shrink-0 accent-[var(--color-accent)]"
                        checked={picked.has(e.path)}
                        disabled={loaded.state === "removing"}
                        onChange={(ev) => toggle(e.path, ev.target.checked)}
                      />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-mono text-xs" dir="ltr" title={e.path}>
                          {e.path}
                        </span>
                        <span className="text-xs text-[var(--color-muted)]">
                          {[e.version && tr("library_version", { version: e.version }), formatBytes(e.size)]
                            .filter(Boolean)
                            .join(" · ")}
                        </span>
                      </span>
                    </label>
                  ))}
                </li>
              ))}
            </ul>
            {extras.sets.some((s) => s.reason === "older") && (
              <p className="text-xs text-[var(--color-muted)]">{tr("collection_extras_older_hint")}</p>
            )}
            {extras.trash ? (
              <Toggle
                checked={forGood}
                disabled={loaded.state === "removing"}
                onChange={setForGood}
                label={tr("collection_extras_for_good")}
                hint={tr("collection_extras_for_good_hint")}
              />
            ) : (
              <p className="text-sm text-[var(--color-warn)]">{tr("collection_extras_no_trash")}</p>
            )}
          </>
        )}
        {loaded.state === "done" && (
          <div role="status" className="flex flex-col gap-2 text-sm">
            <p>
              {tr(loaded.result.mode === "delete" ? "collection_extras_deleted" : "collection_extras_trashed", {
                count: loaded.result.removed.length,
                size: formatBytes(loaded.result.freed),
              })}
            </p>
            {loaded.result.failed.map((f) => (
              <p key={f.path} className="text-[var(--color-bad)]">
                <span className="font-mono text-xs" dir="ltr">
                  {f.path}
                </span>
                : {f.why}
              </p>
            ))}
          </div>
        )}
      </div>
      <div className="mt-4 flex flex-wrap justify-end gap-2">
        <Button onClick={onClose}>{tr(loaded.state === "done" ? "close" : "cancel")}</Button>
        {extras && extras.sets.length > 0 && (
          <Button
            variant={forGood ? "danger" : "primary"}
            disabled={picked.size === 0 || loaded.state === "removing"}
            onClick={() => void remove()}
          >
            {loaded.state === "removing" ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            ) : (
              <Trash2 className="h-4 w-4" aria-hidden />
            )}
            {tr(forGood ? "collection_extras_delete" : "collection_extras_trash", {
              count: picked.size,
              size: formatBytes(bytes),
            })}
          </Button>
        )}
      </div>
    </Dialog>
    {dialog}
    </>
  );
}
