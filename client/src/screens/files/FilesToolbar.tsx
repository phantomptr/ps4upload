// Files' one row of actions, above the path: finding a file, adding files and folders, and the rest.
// The less common ways to add are in a small menu beside the two buttons, everything else is in the
// last one. On a phone the search field takes a line of its own.

import { useState } from "react";
import { useNavigate } from "react-router";
import {
  Archive,
  ChartPie,
  ChevronDown,
  Columns2,
  FileArchive,
  FilePen,
  FilePlus,
  FolderInput,
  FolderPlus,
  HardDrive,
  Link2,
  RefreshCw,
  Ruler,
  Search as SearchIcon,
} from "lucide-react";

import { Button, OverflowMenu, type OverflowMenuItem } from "../../components";
import { filesViewLink } from "../../lib/filesViews";
import { useTr } from "../../state/lang";
import { useMedia } from "../Play/immersive";

const icon = "h-3.5 w-3.5";
/** A round button whose words are its label and tooltip. */
const ROUND = "min-w-9 px-0";

export interface FilesToolbarProps {
  /** The folder on screen. */
  path: string;
  /** Files are on their way to the engine: no second pick meanwhile. */
  adding: boolean;
  onSearch: (pattern: string) => void;
  onAddFiles: () => void;
  /** Left out where a folder can't be picked (a phone's own file window). */
  onAddFolder?: () => void;
  /** An archive, extracted on the way (where it can be picked here). */
  onAddArchive?: () => void;
  /** A path typed on the engine's computer (the web app). */
  onAddByPath?: () => void;
  onAddLink: () => void;
  onNewFolder: () => void;
  onNewText: () => void;
  onRefresh: () => void;
  loading: boolean;
  /** "This computer" beside the PS4; left out in the phone app. */
  twoPane?: { on: boolean; set: (on: boolean) => void };
  measuring: boolean;
  onMeasure: () => void;
  onSnapshot: () => void;
  onSnapshots: () => void;
}

export function FilesToolbar(p: FilesToolbarProps) {
  const tr = useTr();
  const navigate = useNavigate();
  const phone = useMedia("(max-width: 767px)");
  const [query, setQuery] = useState("");
  const root = p.path === "/";

  const ways: OverflowMenuItem[] = [
    ...(p.onAddArchive ? [{ label: tr("upload_archive_here"), icon: <FileArchive className={icon} />, onSelect: p.onAddArchive }] : []),
    ...(p.onAddByPath ? [{ label: tr("upload_by_path"), icon: <HardDrive className={icon} />, onSelect: p.onAddByPath, testId: "files-add-by-path" }] : []),
    { label: tr("fs_link_download"), icon: <Link2 className={icon} />, onSelect: p.onAddLink, disabled: root },
  ];
  const { twoPane } = p;
  const more: OverflowMenuItem[] = [
    ...(phone
      ? [
          { label: tr("new_folder"), icon: <FolderPlus className={icon} />, onSelect: p.onNewFolder },
          { label: tr("refresh"), icon: <RefreshCw className={icon} />, onSelect: p.onRefresh },
          ...(twoPane ? [{ label: tr("files_this_computer"), icon: <Columns2 className={icon} />, onSelect: () => twoPane.set(!twoPane.on) }] : []),
        ]
      : []),
    { label: tr("fileops_new_text"), icon: <FilePen className={icon} />, onSelect: p.onNewText },
    { label: tr("nav_disk_usage"), icon: <ChartPie className={icon} />, onSelect: () => void navigate(filesViewLink("space")), separator: true, testId: "files-space" },
    ...(p.measuring
      ? []
      : [{ label: tr("files_measure"), description: tr("files_measure_hint"), icon: <Ruler className={icon} />, onSelect: p.onMeasure, testId: "files-measure" }]),
    { label: tr("snap_folder"), icon: <Archive className={icon} />, onSelect: p.onSnapshot, disabled: root, separator: true },
    { label: tr("snap_see"), icon: <Archive className={icon} />, onSelect: p.onSnapshots },
  ];

  return (
    <div className="flex flex-wrap items-center gap-2" role="toolbar" aria-label={tr("files_toolbar")}>
      <form
        role="search"
        className="relative flex max-md:order-last max-md:basis-full md:max-w-xs md:min-w-44 md:flex-1"
        onSubmit={(e) => {
          e.preventDefault();
          p.onSearch(query.trim());
        }}
      >
        {/* Pressed with nothing typed it opens the search with its folder and kind. */}
        <button
          type="submit"
          aria-label={tr("nav_search")}
          title={tr("nav_search")}
          className="absolute start-1 top-1/2 grid h-8 w-8 -translate-y-1/2 place-items-center rounded-full text-[var(--color-muted)] hover:text-[var(--color-text)]"
          data-testid="files-search"
        >
          <SearchIcon size={14} aria-hidden />
        </button>
        <input
          type="search"
          enterKeyHint="search"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={tr(root ? "files_search_drives" : "fs_search_folder_placeholder")}
          aria-label={tr(root ? "fs_search_all_drives" : "fs_search_this_folder")}
          title={tr("search_intro")}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          maxLength={255}
          className="min-h-9 w-full min-w-0 rounded-full border border-[var(--color-border)] bg-[var(--color-surface-raised)] ps-9 pe-3 text-sm placeholder:text-[var(--color-muted)]"
        />
      </form>
      <Button variant="primary" loading={p.adding} leftIcon={<FilePlus size={15} aria-hidden />} onClick={p.onAddFiles}>
        {tr("fs_add_files")}
      </Button>
      {p.onAddFolder && (
        <Button
          disabled={p.adding}
          leftIcon={<FolderInput size={15} aria-hidden />}
          onClick={p.onAddFolder}
          aria-label={tr("fs_add_folder")}
          title={tr("fs_add_folder")}
          className={phone ? ROUND : undefined}
        >
          {!phone && tr("fs_add_folder")}
        </Button>
      )}
      <OverflowMenu
        items={ways}
        size="md"
        ariaLabel={tr("files_add_more")}
        triggerVariant="secondary"
        triggerIcon={<ChevronDown size={15} aria-hidden />}
        triggerClassName={ROUND}
      />
      {!phone && (
        <Button leftIcon={<FolderPlus size={15} aria-hidden />} onClick={p.onNewFolder}>
          {tr("new_folder")}
        </Button>
      )}
      {p.measuring && (
        <Button leftIcon={<Ruler size={15} aria-hidden />} onClick={p.onMeasure} data-testid="files-measure">
          {tr("files_measure_stop")}
        </Button>
      )}
      <span className="ms-auto flex items-center gap-2">
        {!phone && twoPane && (
          <button type="button" className="chip min-h-9 gap-2 px-3 text-sm 2xl:px-4" title={tr("files_this_computer")} aria-pressed={twoPane.on} onClick={() => twoPane.set(!twoPane.on)} data-testid="files-two-pane">
            <Columns2 size={14} aria-hidden />
            <span className="max-2xl:sr-only">{tr("files_this_computer")}</span>
          </button>
        )}
        {!phone && (
          <Button
            variant="ghost"
            className={ROUND}
            loading={p.loading}
            leftIcon={<RefreshCw size={15} aria-hidden />}
            onClick={p.onRefresh}
            aria-label={tr("refresh")}
            title={tr("refresh")}
          />
        )}
        <OverflowMenu size="md" triggerClassName={ROUND} items={more} />
      </span>
    </div>
  );
}
