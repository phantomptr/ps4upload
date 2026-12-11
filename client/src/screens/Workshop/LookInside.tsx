/**
 * Look Inside: the files of a PS4 package (or game folder) on the engine's computer, to look
 * through and save one by one. Nothing is changed. `source` is in the address.
 */
import { useEffect, useMemo, useState, type FormEvent } from "react";
import { ArrowLeft, Download, File as FileIcon, Folder, FolderOpen, FolderSearch, PackageOpen, Search } from "lucide-react";
import { listPackagedFiles, packagedFileUrl, type PackagedFile } from "../../api/engine";
import { BrowseEngine } from "../../components/BrowseEngine";
import { Button, Card, EmptyState, ErrorCard, Input, Spinner } from "../../components";
import { downloadToPath, isDesktopApp, pickPackages, pickSavePath } from "../../lib/desktop";
import { errorText, withDetails } from "../../lib/errorText";
import { formatBytes } from "../../lib/format";
import { findFiles, folderOf } from "../../lib/packageTree";
import { useTr } from "../../state/lang";
import { pushNotice } from "../../state/toasts";

/** The most one file can be to be saved by itself (the engine's limit). */
const MAX_ONE = 512 * 1024 * 1024;

type Loaded = { state: "none" } | { state: "loading" } | { state: "failed"; error: unknown } | { state: "ok"; files: PackagedFile[]; count: number; bytes: number; truncated: boolean };

export function LookInside({ source, onSource, onBack, onToFolder }: { source: string; onSource: (path: string) => void; onBack: () => void; onToFolder: () => void }) {
  const tr = useTr();
  const desktop = isDesktopApp();
  const [typed, setTyped] = useState(source);
  const [loaded, setLoaded] = useState<Loaded>({ state: "none" });
  const [dir, setDir] = useState("");
  const [query, setQuery] = useState("");
  const [again, setAgain] = useState(0);
  useEffect(() => {
    setTyped(source);
    setDir("");
    setQuery("");
    if (!source) {
      setLoaded({ state: "none" });
      return;
    }
    let gone = false;
    setLoaded({ state: "loading" });
    listPackagedFiles(source).then(
      (r) => !gone && setLoaded({ state: "ok", ...r }),
      (error: unknown) => !gone && setLoaded({ state: "failed", error }),
    );
    return () => {
      gone = true;
    };
  }, [source, again]);

  const files = loaded.state === "ok" ? loaded.files : null;
  const shown = useMemo(() => {
    if (!files) return { folders: [], files: [] };
    return query.trim() ? { folders: [], files: findFiles(files, query) } : folderOf(files, dir);
  }, [files, dir, query]);

  const pick = async () => {
    try {
      const [p] = await pickPackages(tr("mkpkg_pick_game_package"), tr("install_pkg_filter"));
      if (p) onSource(p);
    } catch (e) {
      pushNotice("critical", withDetails(tr, "dialog_failed", e));
    }
  };
  const save = async (path: string) => {
    const url = packagedFileUrl(source, path);
    const name = path.split("/").pop() ?? path;
    if (!desktop) {
      const a = document.createElement("a");
      a.href = url;
      a.download = name;
      a.click();
      return;
    }
    try {
      const dest = await pickSavePath(name, tr("download_save_as"));
      if (!dest) return;
      await downloadToPath(url, dest, () => undefined);
      pushNotice("success", tr("file_saved_to", { path: dest }));
    } catch (e) {
      pushNotice("critical", errorText(tr, e));
    }
  };

  const parts = dir ? dir.split("/") : [];
  return (
    <div className="flex flex-col gap-4" data-testid="look-inside">
      <div>
        <Button size="sm" variant="ghost" leftIcon={<ArrowLeft size={14} className="rtl:rotate-180" aria-hidden />} onClick={onBack}>
          {tr("game_hub_back_games")}
        </Button>
      </div>
      <Card title={tr("workshop_look_inside")} icon={FolderSearch}>
        <form
          className="flex flex-col gap-2 sm:flex-row sm:items-end"
          onSubmit={(e: FormEvent) => {
            e.preventDefault();
            if (typed.trim()) onSource(typed.trim());
          }}
        >
          <div className="flex-1">
            <Input block label={tr("mkpkg_source_label")} hint={tr("mkpkg_source_hint")} value={typed} onChange={(e) => setTyped(e.target.value)} placeholder={tr("mkpkg_path_placeholder")} dir="ltr" spellCheck={false} autoComplete="off" />
          </div>
          {desktop ? (
            <Button leftIcon={<PackageOpen size={14} aria-hidden />} onClick={() => void pick()}>
              {tr("mkpkg_choose_package")}
            </Button>
          ) : (
            <BrowseEngine kind="any" types={[".pkg"]} onPick={onSource} />
          )}
          <Button type="submit" variant="primary" disabled={!typed.trim()}>
            {tr("workshop_look_inside")}
          </Button>
        </form>
      </Card>
      {loaded.state === "loading" && (
        <p aria-busy="true" className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Spinner />
          {tr("loading")}
        </p>
      )}
      {loaded.state === "failed" && <ErrorCard error={loaded.error} onRetry={() => setAgain((n) => n + 1)} />}
      {loaded.state === "ok" && (
        <Card
          title={tr("mkpkg_files", { files: loaded.count, size: formatBytes(loaded.bytes) })}
          actions={
            /\.pkg$/i.test(source) && (
              <Button size="sm" leftIcon={<Folder size={13} aria-hidden />} onClick={onToFolder} title={tr("workshop_to_folder_hint")}>
                {tr("workshop_to_folder")}
              </Button>
            )
          }
        >
          <div className="flex flex-col gap-3">
            <Input block type="search" leftIcon={<Search size={14} aria-hidden />} value={query} onChange={(e) => setQuery(e.target.value)} placeholder={tr("nav_search")} aria-label={tr("nav_search")} />
            {!query.trim() && (
              <nav className="flex flex-wrap items-center gap-1 font-mono text-xs" dir="ltr">
                <button type="button" className="rounded px-1 hover:underline" onClick={() => setDir("")}>
                  /
                </button>
                {parts.map((p, i) => (
                  <button key={parts.slice(0, i + 1).join("/")} type="button" className="rounded px-1 hover:underline" onClick={() => setDir(parts.slice(0, i + 1).join("/"))}>
                    {p}/
                  </button>
                ))}
              </nav>
            )}
            {shown.folders.length + shown.files.length === 0 ? (
              <EmptyState icon={Search} title={tr("games_no_match")} />
            ) : (
              <ul className="divide-y divide-[var(--color-border)] text-sm">
                {shown.folders.map((f) => (
                  <li key={`d ${f.name}`}>
                    <button type="button" className="flex w-full items-center gap-2 px-1 py-2 text-start hover:bg-[var(--color-surface-2)]" onClick={() => setDir(dir ? `${dir}/${f.name}` : f.name)}>
                      <FolderOpen size={14} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
                      <span className="min-w-0 flex-1 truncate">{f.name}</span>
                      <span className="text-xs tabular-nums text-[var(--color-muted)]">{tr("mkpkg_files", { files: f.files, size: formatBytes(f.bytes) })}</span>
                    </button>
                  </li>
                ))}
                {shown.files.map((f) => (
                  <li key={f.path} className="flex items-center gap-2 px-1 py-1.5">
                    <FileIcon size={14} className="shrink-0 text-[var(--color-muted)]" aria-hidden />
                    <span className="min-w-0 flex-1 truncate" dir="ltr" title={f.path}>
                      {f.name}
                    </span>
                    <span className="text-xs tabular-nums text-[var(--color-muted)]" dir="ltr">
                      {formatBytes(f.size)}
                    </span>
                    <Button size="sm" variant="ghost" disabled={f.size > MAX_ONE} leftIcon={<Download size={13} aria-hidden />} aria-label={`${tr("download")}: ${f.path}`} onClick={() => void save(f.path)} />
                  </li>
                ))}
              </ul>
            )}
          </div>
        </Card>
      )}
    </div>
  );
}
