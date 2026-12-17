/** One copy of a game's package here: what it is, where, how it stands on the PS4 and what can be
 *  done with it: the main action as a button, the rest behind a menu. */
import { useNavigate } from "react-router";
import { Copy, FolderOpen, Info, Loader2, PackageCheck, PackagePlus, PackageSearch, PencilLine, ShieldCheck, Trash2 } from "lucide-react";
import type { CollectionCopy } from "../../api/collection";
import { Badge, Button, OverflowMenu, type OverflowMenuItem } from "../../components";
import { extraKey } from "../../lib/collection";
import { canShowInFolder, showInFolder } from "../../lib/desktop";
import { formatBytes } from "../../lib/format";
import { useFormatDate } from "../../lib/formatDate";
import type { InstallPhase } from "../../lib/gameTabs";
import { installOffer, kindKey, libraryBadge } from "../../lib/library";
import { startCopyChecks, useCopyCheck } from "../../state/copyChecks";
import { useTr } from "../../state/lang";
import { pushNotice } from "../../state/toasts";
import { CopyCheckLine } from "./CopyCheckLine";

/** A package's install on its way: waiting for its turn, or installing. */
export function PhaseLabel({ phase }: { phase: "waiting" | "installing" }) {
  const tr = useTr();
  return (
    <span role="status" className="inline-flex items-center gap-1.5 self-center text-xs text-[var(--color-muted)]">
      {phase === "installing" && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
      {tr(phase === "installing" ? "install_state_installing" : "install_state_waiting")}
    </span>
  );
}

export function CopyRow({
  copy: c,
  installedVersion,
  canInstall,
  phase,
  makeLink,
  trash,
  onInstall,
  onDetails,
  onRemove,
  onRename,
}: {
  copy: CollectionCopy;
  installedVersion: string;
  canInstall: boolean;
  phase: InstallPhase;
  makeLink: string | null;
  /** This computer has a trash: a copy goes there instead of for good. */
  trash: boolean;
  onInstall: () => void;
  onDetails: () => void;
  onRemove: () => void;
  /** Opens Rename… for this copy. */
  onRename: () => void;
}) {
  const tr = useTr();
  const navigate = useNavigate();
  const date = useFormatDate();
  const check = useCopyCheck(c.path);
  const checking = check?.state === "queued" || check?.state === "running";
  const badge = libraryBadge(c, installedVersion);
  const offer = installOffer(c);
  const extra = extraKey(c);
  const here = c.origin === "folder";
  // The PS4 has this very package: installing it again is a menu item.
  const again = c.onPs4 === "installed" || c.onPs4 === "older_or_same";
  const facts = [
    c.folder ? tr("fpkg.make.folder_title") : "",
    tr(kindKey(c.kind)),
    c.version ? tr("library_version", { version: c.version }) : "",
    c.size > 0 ? formatBytes(c.size) : "",
    c.systemVer ? tr("collection.copy_fw", { fw: c.systemVer }) : "",
    c.modified ? tr("collection.modified_on", { date: date(c.modified * 1000, "date") }) : "",
  ].filter(Boolean);

  const copyPath = async () => {
    try {
      await navigator.clipboard.writeText(c.path);
      pushNotice("info", tr("collection.path_copied"));
    } catch {
      pushNotice("warn", c.path);
    }
  };
  const menu: OverflowMenuItem[] = [
    ...(c.folder ? [] : [{ icon: <Info size={12} aria-hidden />, label: tr("pkg_details"), onSelect: onDetails }]),
    ...(canInstall && !c.folder && again && offer !== "needs_game" && !phase
      ? [{ icon: <PackagePlus size={12} aria-hidden />, label: tr("pkglib.reinstall"), onSelect: onInstall }]
      : []),
    ...(makeLink ? [{ icon: <PackageCheck size={12} aria-hidden />, label: tr("nav_make_package"), onSelect: () => void navigate(makeLink) }] : []),
    ...(here
      ? [
          {
            icon: <PackageSearch size={12} aria-hidden />,
            label: tr("workshop_look_inside"),
            onSelect: () => void navigate(`/workshop?view=inside&source=${encodeURIComponent(c.path)}`),
          },
        ]
      : []),
    ...(c.folder
      ? []
      : [
          {
            icon: <ShieldCheck size={12} aria-hidden />,
            label: tr(check ? "copycheck.again" : "copycheck.go"),
            title: tr("collection.check_hint"),
            disabled: checking,
            onSelect: () => void startCopyChecks([c.path]),
          },
        ]),
    // A game folder is renamed only on this computer (the Collection lists no others).
    ...(!c.folder || here
      ? [
          {
            icon: <PencilLine size={12} aria-hidden />,
            label: tr("collection.rename_action"),
            title: tr("collection.rename_hint"),
            testId: "copy-rename",
            onSelect: onRename,
          },
        ]
      : []),
    { icon: <Copy size={12} aria-hidden />, label: tr("collection.copy_path"), onSelect: () => void copyPath() },
    ...(here && canShowInFolder()
      ? [{ icon: <FolderOpen size={12} aria-hidden />, label: tr("show_in_folder"), onSelect: () => void showInFolder(c.path).catch(() => undefined) }]
      : []),
    // A game folder goes whole; only those on this computer are listed.
    ...(!c.folder || here
      ? [
          {
            icon: <Trash2 size={12} aria-hidden />,
            // A server has no trash: a copy there is deleted for good, after a question.
            label: tr(trash && here ? "collection.trash_go" : "collection.delete_action"),
            destructive: true,
            separator: true,
            onSelect: onRemove,
          },
        ]
      : []),
  ];
  return (
    <li className="flex flex-wrap items-center justify-between gap-2 rounded-[var(--radius-field)] bg-[var(--color-surface-2)] px-3 py-2" data-testid="game-copy">
      <div className="min-w-0 flex-[1_1_12rem]">
        <p className="truncate text-sm" dir="auto" title={c.path}>
          {c.file}
        </p>
        <p className="text-xs text-[var(--color-muted)]">{facts.join(" · ")}</p>
        <p className="truncate font-mono text-xs text-[var(--color-muted)]" dir="ltr" title={c.place}>
          {c.place}
        </p>
        <p className="mt-1 flex flex-wrap gap-1">
          {c.newest && c.kind !== "other" && <Badge tone="muted">{tr("collection_newest")}</Badge>}
          {badge && <Badge tone={badge.tone}>{tr(badge.key, badge.params)}</Badge>}
          {extra && <Badge tone="warn">{tr(extra)}</Badge>}
        </p>
        <CopyCheckLine path={c.path} />
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {canInstall &&
          !c.folder &&
          (phase ? (
            <PhaseLabel phase={phase} />
          ) : (
            offer === "yes" &&
            !again && (
              <Button onClick={onInstall} aria-label={tr("library_install_name", { name: c.file })}>
                <PackagePlus className="h-4 w-4" aria-hidden />
                {tr("library_install")}
              </Button>
            )
          ))}
        {c.folder && makeLink && (
          <Button size="sm" leftIcon={<PackageCheck size={13} aria-hidden />} onClick={() => void navigate(makeLink)}>
            {tr("nav_make_package")}
          </Button>
        )}
        <OverflowMenu items={menu} ariaLabel={tr("fileops_more_name", { name: c.file })} buttonTitle={tr("collection.more_actions")} />
      </div>
    </li>
  );
}
