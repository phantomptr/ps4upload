/**
 * Which folders Games looks in for packages: on this computer (or the computer the engine runs
 * on) and on saved servers, how often it looks again, and covers from the internet.
 */
import { useEffect, useState, type FormEvent } from "react";
import { useNavigate } from "react-router";
import { FolderPlus, Plus, Server, Trash2 } from "lucide-react";
import type { CollectionSettings } from "../../api/collection";
import { listSources, parseSourcePath, sourcePath, type Source } from "../../api/engine";
import { BrowseEngine } from "../../components/BrowseEngine";
import { Button, Dialog, Input, Select, Toggle } from "../../components";
import { isDesktopApp, pickFolder } from "../../lib/desktop";
import { withDetails } from "../../lib/errorText";
import { LOOK_AGAIN_CHOICES } from "../../lib/lookAgain";
import { useTr } from "../../state/lang";

export function FoldersModal({
  settings,
  missing,
  busy,
  lookAgain,
  onLookAgain,
  onChange,
  onClose,
}: {
  settings: CollectionSettings;
  /** Folders the last scan could not find. */
  missing: readonly string[];
  busy: boolean;
  /** Seconds between looks; 0: only when asked. */
  lookAgain: number;
  onLookAgain: (seconds: number) => void;
  onChange: (next: { folders?: string[]; onlineCovers?: boolean }) => void;
  onClose: () => void;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const desktop = isDesktopApp();
  const [typed, setTyped] = useState("");
  const [notice, setNotice] = useState("");
  const [servers, setServers] = useState<Source[]>([]);
  /** The server a folder is being added on, and the path typed. */
  const [on, setOn] = useState<{ source: Source; path: string } | null>(null);
  useEffect(() => {
    let gone = false;
    listSources({ quiet: true }).then(
      (l) => !gone && setServers(l),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, []);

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
  /** `remote://<id>/<path>` as "NAS · /games"; a folder here as it is. */
  const shown = (f: string) => {
    const r = parseSourcePath(f);
    if (!r) return f;
    return `${servers.find((s) => s.id === r.id)?.name ?? r.id} · ${r.path}`;
  };
  const every = (secs: number) =>
    secs < 3600 ? tr("collection.every_m", { n: secs / 60 }) : tr("collection.every_h", { n: secs / 3600 });

  return (
    <Dialog title={tr("collection.folders_title")} onClose={onClose} wide>
      {settings.folders.length === 0 && <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("collection_no_folders")}</p>}
      <ul className="mb-3 flex flex-col gap-1.5">
        {settings.folders.map((f) => (
          <li key={f} className="flex items-center gap-2 rounded-2xl border border-[var(--glass-edge)] bg-[var(--color-surface)] px-3 py-2">
            {f.startsWith("remote://") && <Server size={13} className="shrink-0 text-[var(--color-muted)]" aria-hidden />}
            <div className="min-w-0 flex-1">
              <span className="block break-all font-mono text-xs" dir="ltr" title={f}>
                {shown(f)}
              </span>
              {missing.includes(f) && (
                <span className="mt-1 inline-block rounded-full bg-[var(--color-bad-soft)] px-2 py-0.5 text-[0.6875rem] text-[var(--color-bad)]">
                  {tr("collection.folder_missing")}
                </span>
              )}
            </div>
            <button
              type="button"
              disabled={busy}
              onClick={() => onChange({ folders: settings.folders.filter((x) => x !== f) })}
              className="shrink-0 rounded p-1.5 text-[var(--color-muted)] hover:text-[var(--color-bad)]"
              title={tr("collection.remove_folder")}
              aria-label={tr("library_remove_folder", { folder: shown(f) })}
            >
              <Trash2 size={14} aria-hidden />
            </button>
          </li>
        ))}
      </ul>
      {desktop ? (
        <Button size="sm" variant="primary" disabled={busy} leftIcon={<FolderPlus size={14} aria-hidden />} onClick={() => void pick()}>
          {tr("collection.add_folder")}
        </Button>
      ) : (
        <form onSubmit={submit} className="flex flex-col gap-2 sm:flex-row sm:items-end">
          <div className="flex-1">
            <Input
              block
              label={tr("library_folder_path")}
              value={typed}
              onChange={(e) => setTyped(e.target.value)}
              placeholder={tr("library_folder_placeholder")}
              autoComplete="off"
              spellCheck={false}
              dir="ltr"
            />
          </div>
          <BrowseEngine kind="folder" disabled={busy} onPick={(p) => add([p])} />
          <Button type="submit" variant="primary" disabled={!typed.trim() || busy}>
            {tr("collection.add_folder")}
          </Button>
        </form>
      )}
      <div className="mt-3 flex flex-wrap items-center gap-2">
        {servers.map((s) => (
          <Button key={s.id} size="sm" leftIcon={<Server size={14} aria-hidden />} onClick={() => setOn({ source: s, path: "/" })}>
            {tr("collection.add_server_folder", { name: s.name })}
          </Button>
        ))}
        {/* A server not saved yet: saved under Shared Folders first. */}
        <Button
          size="sm"
          variant="ghost"
          leftIcon={<Plus size={14} aria-hidden />}
          onClick={() => {
            onClose();
            void navigate("/shared-folders");
          }}
        >
          {tr("browse_add_connection")}
        </Button>
      </div>
      {on && (
        <form
          className="mt-2 flex flex-col gap-2 sm:flex-row sm:items-end"
          onSubmit={(e) => {
            e.preventDefault();
            add([sourcePath(on.source.id, on.path.trim() || "/")]);
            setOn(null);
          }}
        >
          <div className="flex-1">
            <Input
              block
              label={tr("collection.pick_server_folder", { name: on.source.name })}
              value={on.path}
              onChange={(e) => setOn({ ...on, path: e.target.value })}
              autoComplete="off"
              spellCheck={false}
              dir="ltr"
            />
          </div>
          <Button type="submit" variant="primary" disabled={busy}>
            {tr("collection.add_folder")}
          </Button>
        </form>
      )}
      <div className="mt-5 flex flex-col gap-4">
        <Select
          label={tr("collection.refresh")}
          value={String(lookAgain)}
          onChange={(e) => onLookAgain(Number(e.target.value))}
          options={[{ value: "0", label: tr("collection.refresh_off") }, ...LOOK_AGAIN_CHOICES.map((s) => ({ value: String(s), label: every(s) }))]}
          hint={tr("collection.refresh_hint")}
        />
        <Toggle
          checked={settings.onlineCovers}
          disabled={busy}
          onChange={(v) => onChange({ onlineCovers: v })}
          label={tr("collection_online_covers")}
          hint={tr("collection_online_covers_hint")}
        />
      </div>
      {notice && (
        <p role="alert" className="mt-3 text-sm text-[var(--color-bad)]">
          {notice}
        </p>
      )}
    </Dialog>
  );
}
