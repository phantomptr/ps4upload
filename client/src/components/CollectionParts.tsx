/**
 * Pieces the Games grid and a game's page share: a game's cover and the extra copies dialog.
 */
import { useEffect, useMemo, useState } from "react";
import clsx from "clsx";
import { Loader2, Trash2 } from "lucide-react";
import {
  collectionCoverUrl,
  getExtras,
  removeExtras,
  type Extras,
  type RemoveResult,
} from "../api/collection";
import { gameIconUrl } from "../api/engine";
import { Badge } from "./Badge";
import { Button } from "./Button";
import { useConfirm } from "./ConfirmDialog";
import { Dialog } from "./Dialog";
import { ErrorCard } from "./ErrorCard";
import { Toggle } from "./Toggle";
import { logAction } from "../lib/appLog";
import { defaultPicks, pickedBytes } from "../lib/collection";
import { stayedText } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { initials } from "../lib/games";
import { useTr } from "../state/lang";

/** A game's picture (from a package, the PS4, or looked up online), else its initials. */
export function CollectionCover({
  titleId,
  name,
  addr,
  ps4Icon = false,
  className,
}: {
  titleId: string;
  name: string;
  addr?: string;
  /** The PS4's own icon for it: nothing of it on this computer to read a cover from. */
  ps4Icon?: boolean;
  className?: string;
}) {
  const [failed, setFailed] = useState(false);
  const src = !titleId ? "" : ps4Icon && addr ? gameIconUrl(addr, titleId) : collectionCoverUrl(titleId, addr);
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
                : {stayedText(tr, f, f.path.split(/[\\/]/).pop() || f.path)}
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
