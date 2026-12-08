import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link } from "react-router";
import clsx from "clsx";
import { FolderOpen, HardDriveDownload, Loader2, RefreshCw } from "lucide-react";
import {
  backupSaves,
  EngineError,
  gameIconUrl,
  listGames,
  listSaves,
  type Game,
} from "../api/engine";
import { Button } from "../components/Button";
import { Card, PageHeader } from "../components/Card";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { logAction } from "../lib/appLog";
import { isDesktopApp, pickSaveFolder, showInFolder } from "../lib/desktop";
import { errorText, needsConnection } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { initials } from "../lib/games";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import { groupSaves, type SaveGroup } from "../lib/saves";
import { useTr, type Translator } from "../state/lang";
import { useSelectedConsole } from "../state/selectedConsole";

/** The last folder backups went to on this computer. */
const LAST_FOLDER_KEY = "ps4upload.saves.backupFolder";

type ListState =
  | { state: "loading" }
  | { state: "ok"; groups: SaveGroup[] }
  | { state: "error"; text: string; connection: boolean };

type RowState =
  | { state: "working" }
  | { state: "done"; folder: string }
  | { state: "error"; text: string };

export default function Saves() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_saves")} description={tr("saves_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          <SavesView key={ps4.addr} addr={ps4.addr} />
        </>
      ) : (
        <NeedConsole />
      )}
    </div>
  );
}

/** Where backups go: the folder picked on the desktop (remembered), or undefined for the
 *  engine's own data folder (the dialog closed, or no dialog in a browser). */
async function chooseFolder(tr: Translator): Promise<string | undefined> {
  if (!isDesktopApp()) return undefined;
  const last = safeGetItem(LAST_FOLDER_KEY) ?? undefined;
  const picked = await pickSaveFolder(tr("saves_pick_folder"), last).catch(() => null);
  if (!picked) return undefined;
  safeSetItem(LAST_FOLDER_KEY, picked);
  return picked;
}

function backupError(tr: Translator, e: unknown): string {
  if (e instanceof EngineError && e.status === 404 && e.reason === "not_found") return tr("saves_none_left");
  return errorText(tr, e);
}

function SavesView({ addr }: { addr: string }) {
  const tr = useTr();
  const [list, setList] = useState<ListState>({ state: "loading" });
  const [games, setGames] = useState<Map<string, Game>>(() => new Map());
  const [busy, setBusy] = useState(false);
  const [rows, setRows] = useState<Record<string, RowState>>({});
  const [running, setRunning] = useState(false);
  const [summary, setSummary] = useState("");
  // A newer load wins over an older one still on its way.
  const seq = useRef(0);

  const load = useCallback(async () => {
    const mine = ++seq.current;
    setBusy(true);
    // Names and icons only: the list still shows without them.
    listGames(addr).then(
      (g) => seq.current === mine && setGames(new Map(g.map((x) => [x.titleId, x]))),
      () => undefined,
    );
    try {
      const titles = await listSaves(addr);
      if (seq.current === mine) setList({ state: "ok", groups: groupSaves(titles) });
    } catch (e) {
      if (seq.current === mine)
        setList({ state: "error", text: errorText(tr, e), connection: needsConnection(e) });
    } finally {
      if (seq.current === mine) setBusy(false);
    }
  }, [addr, tr]);

  useEffect(() => {
    void load();
  }, [load]);

  const groups = useMemo(() => (list.state === "ok" ? list.groups : []), [list]);

  const backUp = async (titleIds: string[], dest: string | undefined): Promise<number> => {
    let done = 0;
    for (const id of titleIds) {
      setRows((r) => ({ ...r, [id]: { state: "working" } }));
      logAction(`saves: back up ${id}`);
      try {
        const b = await backupSaves(addr, id, dest);
        setRows((r) => ({ ...r, [id]: { state: "done", folder: b.folder } }));
        done++;
      } catch (e) {
        setRows((r) => ({ ...r, [id]: { state: "error", text: backupError(tr, e) } }));
      }
    }
    return done;
  };

  const run = async (titleIds: string[]) => {
    setRunning(true);
    setSummary("");
    try {
      const dest = await chooseFolder(tr);
      const done = await backUp(titleIds, dest);
      if (titleIds.length > 1) setSummary(tr("saves_all_done", { done, total: titleIds.length }));
    } finally {
      setRunning(false);
    }
  };

  return (
    <Card
      title={list.state === "ok" ? tr("saves_count", { count: groups.length }) : tr("saves_list")}
      actions={
        <>
          <Button onClick={() => void load()} disabled={busy || running}>
            {busy ? (
              <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
            ) : (
              <RefreshCw className="h-4 w-4" aria-hidden />
            )}
            {tr("refresh")}
          </Button>
          <Button
            variant="primary"
            onClick={() => void run(groups.map((g) => g.titleId))}
            disabled={running || groups.length === 0}
          >
            <HardDriveDownload className="h-4 w-4" aria-hidden />
            {tr("saves_backup_all")}
          </Button>
        </>
      }
    >
      {isDesktopApp() && <p className="mb-3 text-sm text-[var(--color-muted)]">{tr("saves_folder_hint")}</p>}
      {summary && (
        <p role="status" className="mb-3 text-sm">
          {summary}
        </p>
      )}

      {list.state === "loading" && (
        <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          {tr("saves_reading")}
        </p>
      )}
      {list.state === "error" && (
        <div className="flex flex-col gap-2 text-sm">
          <p role="alert" className="text-[var(--color-bad)]">
            {list.text}
          </p>
          {list.connection && (
            <Link
              to="/connection"
              className="font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
            >
              {tr("open_connection")}
            </Link>
          )}
        </div>
      )}
      {list.state === "ok" && groups.length === 0 && (
        <p className="text-sm text-[var(--color-muted)]">{tr("saves_empty")}</p>
      )}

      {groups.length > 0 && (
        <ul className="flex flex-col divide-y divide-[var(--color-border)]">
          {groups.map((g) => (
            <SaveRow
              key={g.titleId}
              addr={addr}
              group={g}
              game={games.get(g.titleId)}
              row={rows[g.titleId]}
              disabled={running}
              onBackUp={() => void run([g.titleId])}
            />
          ))}
        </ul>
      )}
    </Card>
  );
}

function SaveRow({
  addr,
  group,
  game,
  row,
  disabled,
  onBackUp,
}: {
  addr: string;
  group: SaveGroup;
  game?: Game;
  row?: RowState;
  disabled: boolean;
  onBackUp: () => void;
}) {
  const tr = useTr();
  const name = game?.name ?? group.titleId;
  const multiUser = new Set(group.saves.map((s) => s.user)).size > 1;
  return (
    <li className="flex flex-col gap-2 py-3">
      <div className="flex items-center gap-3">
        <TitleIcon addr={addr} titleId={group.titleId} name={name} />
        <div className="min-w-0 flex-1">
          <p className="truncate text-sm font-medium" title={name}>
            {name}
          </p>
          <p className="text-xs text-[var(--color-muted)]">
            <span className="font-mono" dir="ltr">
              {group.titleId}
            </span>
            {" · "}
            {tr("saves_number", { count: group.saves.length })}
            {" · "}
            <span dir="ltr">{formatBytes(group.size)}</span>
          </p>
        </div>
        <Button onClick={onBackUp} disabled={disabled}>
          {row?.state === "working" ? (
            <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          ) : (
            <HardDriveDownload className="h-4 w-4" aria-hidden />
          )}
          {row?.state === "working" ? tr("saves_backing_up") : tr("saves_backup")}
        </Button>
      </div>

      {group.saves.length > 0 && (
        <details className="ms-13 text-sm">
          <summary className="cursor-pointer text-[var(--color-muted)]">{tr("saves_details")}</summary>
          <ul className="mt-1 flex flex-col gap-0.5">
            {group.saves.map((s) => (
              <li key={`${s.user}/${s.name}`} className="flex flex-wrap items-baseline gap-2">
                <span className="font-mono" dir="ltr">
                  {s.name}
                </span>
                {multiUser && (
                  <span className="text-xs text-[var(--color-muted)]">{tr("saves_user", { user: s.user })}</span>
                )}
                <span className="text-xs text-[var(--color-muted)]" dir="ltr">
                  {formatBytes(s.size)}
                </span>
                {!s.complete && (
                  <span className="text-xs text-[var(--color-warn)]">{tr("saves_incomplete")}</span>
                )}
              </li>
            ))}
          </ul>
        </details>
      )}

      {row?.state === "done" && (
        <div className="ms-13 flex flex-wrap items-center gap-2 text-sm">
          <p role="status" className="text-[var(--color-good)]">
            {tr("saves_saved_to", { folder: row.folder })}
          </p>
          {isDesktopApp() && row.folder && (
            <Button variant="ghost" onClick={() => void showInFolder(row.folder).catch(() => undefined)}>
              <FolderOpen className="h-4 w-4" aria-hidden />
              {tr("saves_open_folder")}
            </Button>
          )}
        </div>
      )}
      {row?.state === "error" && (
        <p role="alert" className="ms-13 text-sm text-[var(--color-bad)]">
          {row.text}
        </p>
      )}
    </li>
  );
}

/** The game's icon, or its initials when it has none. */
function TitleIcon({ addr, titleId, name }: { addr: string; titleId: string; name: string }) {
  const [failed, setFailed] = useState(false);
  const box = "h-10 w-10 shrink-0 overflow-hidden rounded-[var(--radius-control)] bg-[var(--color-surface-3)]";
  if (failed) {
    return (
      <span
        className={clsx(box, "flex items-center justify-center text-xs font-semibold text-[var(--color-muted)]")}
        aria-hidden
      >
        {initials(name)}
      </span>
    );
  }
  return (
    <img
      src={gameIconUrl(addr, titleId)}
      alt=""
      loading="lazy"
      decoding="async"
      onError={() => setFailed(true)}
      className={clsx(box, "object-cover")}
    />
  );
}
