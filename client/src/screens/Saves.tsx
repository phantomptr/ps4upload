import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Link, useSearchParams } from "react-router";
import clsx from "clsx";
import {
  ArchiveRestore,
  FolderOpen,
  Gamepad2,
  HardDriveDownload,
  Loader2,
  RefreshCw,
  Search,
} from "lucide-react";
import {
  backupSaves,
  backupSavesProgress,
  EngineError,
  gameIconUrl,
  getRunningApp,
  listGames,
  listSaveBackups,
  listSaves,
  listTransfers,
  listUsers,
  restoreSaves,
  type Game,
  type Ps4User,
  type SaveBackupProgress,
  type SaveRestore,
  type CutOffRestore,
  type SaveVersion,
  type Transfer,
} from "../api/engine";
import { BrowseEngine } from "../components/BrowseEngine";
import { Button } from "../components/Button";
import { Callout, EmptyState, ErrorCard, RateFigures } from "../components";
import { Card, PageHeader } from "../components/Card";
import { useConfirm } from "../components/ConfirmDialog";
import { CutOffNotice } from "../components/CutOffNotice";
import { Dialog } from "../components/Dialog";
import { NotActivatedNote } from "../components/NotActivatedNote";
import { ProgressBar } from "../components/ProgressBar";
import { ConsoleLine, NeedConsole } from "../components/NeedConsole";
import { AutoBackupCard } from "../components/AutoBackupCard";
import { VersionsDialog } from "../components/VersionsDialog";
import { logAction } from "../lib/appLog";
import { errorWords, followTransfers, useActivity } from "../state/activity";
import { canPickFolder, isDesktopApp, pickSaveFolder, canShowInFolder, showInFolder } from "../lib/desktop";
import { errorText, needsConnection, withDetails } from "../lib/errorText";
import { formatBytes } from "../lib/format";
import { initials } from "../lib/games";
import { notActivatedIn } from "../lib/saveActivation";
import { safeGetItem, safeSetItem } from "../lib/safeStorage";
import {
  filterSaves,
  groupSaves,
  lastBackupKey,
  lastBackups,
  madeElsewhere,
  madeOnLabel,
  ps4IdAt,
  restoreProgress,
  restoreStartFolder,
  SAVE_ORDERS,
  saveUserName,
  sortSaves,
  type MadeOn,
  type SaveGroup,
  type SaveOrder,
} from "../lib/saves";
import { OfflineBackups } from "../components/OfflineBackups";
import { SavesConvertCard, SavesCopyCard, SavesUsbCard } from "../components/SavesElsewhere";
import { formatAgo, formatDate } from "../lib/formatDate";
import { useLangStore, useTr, type Translator } from "../state/lang";
import { useConsolesStore } from "../state/consoles";
import { useSelectedConsole } from "../state/selectedConsole";
import { ShareSave } from "./Share/ShareSave";

/** The last folder a backup made elsewhere was restored from. */
const LAST_FOLDER_KEY = "ps4upload.saves.backupFolder";
/** The order the list was last put in. */
const ORDER_KEY = "ps4upload.saves.order";
/** How often a restore's uploads are looked at. */
const RESTORE_POLL_MS = 1000;
/** How often a running backup's figures are asked for. */
const BACKUP_POLL_MS = 1000;
/** The transfer list failing this many times in a row ends the wait. */
const RESTORE_POLL_TRIES = 5;

type ListState =
  | { state: "loading" }
  | { state: "ok"; groups: SaveGroup[] }
  | { state: "error"; error: unknown; connection: boolean };

type RowState =
  | { state: "working"; progress?: SaveBackupProgress }
  | { state: "done"; folder: string }
  | { state: "restoring"; done: number; total: number; bytesDone?: number; bytesTotal?: number }
  | { state: "restored"; safety: string; skipped: string[] }
  /** `safety`: a restore failed after the copy of the PS4's saves was made. */
  | { state: "error"; text: string; safety?: string; skipped?: string[] };

/** A restore waiting for the user's yes. */
interface RestoreAsk {
  titleId: string;
  name: string;
  /** The users with saves of this game on the PS4 now: whose saves a restore can replace. */
  users: string[];
  /** The backup folder; "" in a browser until the user types it. */
  folder: string;
  /** Where that backup was made, when it is known. */
  from?: MadeOn;
}

const wait = (ms: number) =>
  new Promise<void>((resolve) => setTimeout(resolve, ms));

export default function Saves() {
  const tr = useTr();
  const ps4 = useSelectedConsole();
  return (
    <div className="app-page flex flex-col gap-4">
      <PageHeader title={tr("nav_saves")} description={tr("saves_intro")} />
      {ps4 ? (
        <>
          <ConsoleLine name={ps4.name} addr={ps4.addr} />
          {/* On a phone the games come first: the settings card is three screens long there. */}
          <div className="max-md:order-1">
            <AutoBackupCard key={`auto-${ps4.addr}`} addr={ps4.addr} />
          </div>
          <SavesView key={ps4.addr} addr={ps4.addr} name={ps4.name} />
          <div className="flex flex-col gap-4 max-md:order-2">
            <SavesUsbCard key={`usb-${ps4.addr}`} addr={ps4.addr} />
            <SavesCopyCard key={`copy-${ps4.addr}`} addr={ps4.addr} />
            <SavesConvertCard key={`convert-${ps4.addr}`} addr={ps4.addr} />
          </div>
        </>
      ) : (
        <>
          <NeedConsole />
          <OfflineBackups />
        </>
      )}
    </div>
  );
}

function backupError(tr: Translator, e: unknown): string {
  if (e instanceof EngineError && e.status === 404 && e.reason === "not_found")
    return tr("saves_none_left");
  return errorText(tr, e);
}

function restoreError(tr: Translator, e: unknown): string {
  if (e instanceof EngineError && e.reason === "game_running")
    return tr("saves_restore_game_running");
  if (e instanceof EngineError && e.reason === "nothing_to_restore")
    return tr("saves_restore_nothing");
  if (e instanceof EngineError && e.reason === "wrong_title")
    return tr("saves_restore_wrong_title");
  return errorText(tr, e);
}

/** Runs `work` (a backup of `titleId`) and, while it runs, hands the engine's figures for it to
 *  `onProgress` every second. An engine without the figures (404) is simply not asked again. */
async function followBackup<T>(
  addr: string,
  titleId: string,
  onProgress: (p: SaveBackupProgress) => void,
  work: Promise<T>,
): Promise<T> {
  let over = false;
  void (async () => {
    while (!over) {
      await wait(BACKUP_POLL_MS);
      if (over) return;
      try {
        const p = await backupSavesProgress(addr, titleId);
        if (!over && p.running) onProgress(p);
      } catch (e) {
        if (e instanceof EngineError && e.status === 404) return;
      }
    }
  })();
  try {
    return await work;
  } finally {
    over = true;
  }
}

/** The engine's transfer list, asked again a few times when it fails. */
async function transfersNow(): Promise<Transfer[]> {
  for (let tries = 1; ; tries++) {
    try {
      return await listTransfers();
    } catch (e) {
      if (tries >= RESTORE_POLL_TRIES) throw e;
      await wait(RESTORE_POLL_MS);
    }
  }
}

/** The saves on a PS4, to back up and put back. `only`: one game's, on its page. */
export function SavesView({ addr, name: ps4Name, only }: { addr: string; name?: string; only?: string }) {
  const tr = useTr();
  // The PS4 as a question names it: a restore says where the saves go, by name and address.
  const ps4Label = ps4Name ? `${ps4Name} (${addr})` : addr;
  const [list, setList] = useState<ListState>({ state: "loading" });
  const [games, setGames] = useState<Map<string, Game>>(() => new Map());
  // Whose saves each user folder holds, and when each game was last backed up.
  const [users, setUsers] = useState<Ps4User[]>([]);
  const [backedUp, setBackedUp] = useState<ReadonlyMap<string, number> | null>(null);
  const [backups, setBackups] = useState<readonly SaveVersion[]>([]);
  const [backupDir, setBackupDir] = useState("");
  const [cutOff, setCutOff] = useState<readonly CutOffRestore[]>([]);
  const consoles = useConsolesStore((s) => s.consoles);
  const [query, setQuery] = useState("");
  const [user, setUser] = useState("");
  const [order, setOrder] = useState<SaveOrder>(() => SAVE_ORDERS.find((o) => o === safeGetItem(ORDER_KEY)) ?? "recent");
  // A game's page links here with its title ID: the list shows that game. Used up, so the search
  // can be changed after.
  const [params, setParams] = useSearchParams();
  const asked = only ? null : params.get("game");
  useEffect(() => {
    if (asked === null) return;
    setQuery(asked);
    setUser("");
    setParams(
      (p) => {
        const q = new URLSearchParams(p);
        q.delete("game");
        return q;
      },
      { replace: true },
    );
  }, [asked, setParams]);
  const [busy, setBusy] = useState(false);
  const [rows, setRows] = useState<Record<string, RowState>>({});
  const [running, setRunning] = useState(false);
  const [summary, setSummary] = useState("");
  /** The folder window did not open. */
  const [pickError, setPickError] = useState<string | null>(null);
  const [ask, setAsk] = useState<RestoreAsk | null>(null);
  /** The game whose backups are listed. */
  const [versionsOf, setVersionsOf] = useState<string | null>(null);
  // A newer load wins over an older one still on its way.
  const seq = useRef(0);
  /** The restore whose uploads are followed to their end. */
  const [following, setFollowing] = useState<{ titleId: string; res: SaveRestore } | null>(null);

  /** The backups on this computer: the "Backed up" of each row. */
  const loadBackups = useCallback(() => {
    listSaveBackups(undefined, { quiet: true }).then(
      (r) => {
        setBackups(r.backups);
        setBackupDir(r.dir);
        setCutOff(r.cutOff);
        setBackedUp(lastBackups(r.backups, addr));
      },
      () => undefined,
    );
  }, [addr]);
  const load = useCallback(async () => {
    const mine = ++seq.current;
    setBusy(true);
    loadBackups();
    // Names only: their folders' names show without them.
    listUsers(addr, { quiet: true }).then(
      (u) => seq.current === mine && setUsers(u),
      () => undefined,
    );
    // Names and icons only: the list still shows without them.
    listGames(addr).then(
      (g) =>
        seq.current === mine && setGames(new Map(g.map((x) => [x.titleId, x]))),
      () => undefined,
    );
    try {
      const titles = await listSaves(addr);
      if (seq.current === mine)
        setList({ state: "ok", groups: groupSaves(titles).filter((g) => !only || g.titleId === only) });
    } catch (e) {
      if (seq.current === mine)
        setList({
          state: "error",
          error: e,
          connection: needsConnection(e),
        });
    } finally {
      if (seq.current === mine) setBusy(false);
    }
  }, [addr, loadBackups, only]);

  useEffect(() => {
    void load();
  }, [load]);

  const groups = useMemo(
    () => (list.state === "ok" ? list.groups : []),
    [list],
  );
  const shown = useMemo(() => {
    const nameOf = (id: string) => games.get(id)?.name;
    return sortSaves(filterSaves(groups, query, user, nameOf), order, nameOf);
  }, [groups, query, user, games, order]);
  const userName = (folder: string) => saveUserName(users, folder);
  /** The users with saves here, to pick one. */
  const owners = useMemo(() => [...new Set(groups.flatMap((g) => g.saves.map((s) => s.user)))], [groups]);
  // The user picked has no saves left here.
  const picked = owners.includes(user) ? user : "";
  if (picked !== user) setUser(picked);

  /** Into the backup folder, where the lists here read them from. (A window asked for a folder on
   *  each press, and what went anywhere else was "Not backed up yet" the next time.) */
  const backUp = async (titleIds: string[]): Promise<number> => {
    let done = 0;
    for (const id of titleIds) {
      setRows((r) => ({ ...r, [id]: { state: "working" } }));
      logAction(`saves: back up ${id}`);
      const { start, finish } = useActivity.getState();
      const act = start("save_backup", games.get(id)?.name ?? id, { addr });
      try {
        const b = await followBackup(
          addr,
          id,
          (progress) =>
            setRows((r) =>
              r[id]?.state === "working" ? { ...r, [id]: { state: "working", progress } } : r,
            ),
          backupSaves(addr, id),
        );
        finish(act, "done", { detail: b.folder });
        if (b.folder) safeSetItem(lastBackupKey(id), b.folder);
        setRows((r) => ({ ...r, [id]: { state: "done", folder: b.folder } }));
        setBackedUp((m) => new Map(m ?? []).set(id, Date.now()));
        done++;
      } catch (e) {
        finish(act, "failed", { error: errorWords(e) });
        setRows((r) => ({
          ...r,
          [id]: { state: "error", text: backupError(tr, e) },
        }));
      }
    }
    return done;
  };

  const { confirm, dialog: question } = useConfirm();
  const run = async (titleIds: string[]) => {
    setRunning(true);
    setSummary("");
    setPickError(null);
    try {
      // The game that is open may be writing its save this moment: it goes last, after a question.
      // When the PS4 doesn't say what runs, the backup is made as asked.
      const open = await getRunningApp(addr, { quiet: true }).then(
        (r) => (r.running && r.titleId && titleIds.includes(r.titleId) ? r.titleId : null),
        () => null,
      );
      let done = await backUp(titleIds.filter((id) => id !== open));
      if (open) {
        const name = games.get(open)?.name ?? open;
        const anyway = await confirm({
          title: tr("saves_running_title", { game: name }),
          body: tr("saves_running_body", { name }),
          confirmLabel: tr("saves_running_now"),
        });
        if (anyway) done += await backUp([open]);
      }
      loadBackups();
      if (titleIds.length > 1)
        setSummary(tr("saves_all_done", { done, total: titleIds.length }));
    } finally {
      setRunning(false);
    }
  };

  /** The users who have saves of this game on the PS4 now, in the list's order. */
  const usersWith = (titleId: string): string[] => [
    ...new Set((groups.find((g) => g.titleId === titleId)?.saves ?? []).map((s) => s.user)),
  ];
  /** A backup that is not in the list: the folder window in the app (opening at this game's last
   *  backup), a typed path in a browser. Then the confirmation. Restore… itself opens the list. */
  const askOtherFolder = async (titleId: string) => {
    setPickError(null);
    const name = games.get(titleId)?.name ?? titleId;
    const users = usersWith(titleId);
    if (!isDesktopApp()) {
      // No folder picker: start from the last backup of this game, when there is one.
      setAsk({
        titleId,
        name,
        users,
        folder: safeGetItem(lastBackupKey(titleId)) ?? "",
      });
      return;
    }
    const start = restoreStartFolder(
      titleId,
      safeGetItem(lastBackupKey(titleId)),
      safeGetItem(LAST_FOLDER_KEY),
    );
    try {
      const picked = await pickSaveFolder(tr("saves_restore_pick"), start);
      if (!picked) return;
      safeSetItem(LAST_FOLDER_KEY, picked);
      setAsk({ titleId, name, users, folder: picked });
    } catch (e) {
      setPickError(withDetails(tr, "dialog_failed", e));
    }
  };

  const restore = async (titleId: string, folder: string) => {
    setAsk(null);
    setRunning(true);
    setSummary("");
    setRows((r) => ({
      ...r,
      [titleId]: { state: "restoring", done: 0, total: 0 },
    }));
    logAction(`saves: restore ${titleId}`);
    const { start, finish } = useActivity.getState();
    const act = start("save_restore", games.get(titleId)?.name ?? titleId, { addr, detail: folder });
    try {
      const res = await restoreSaves(addr, titleId, folder);
      // The history follows the uploads that put the saves back, even after this screen closes.
      followTransfers(act, res.transfers);
      setFollowing({ titleId, res });
    } catch (e) {
      finish(act, "failed", { error: errorWords(e) });
      setRows((r) => ({ ...r, [titleId]: { state: "error", text: restoreError(tr, e) } }));
      setRunning(false);
    }
  };

  // Follows a restore's uploads. Hidden, the screen looks no more; shown again, it goes on from
  // there, so the buttons come back however long the person was elsewhere.
  useEffect(() => {
    if (!following) return;
    let gone = false;
    const { titleId, res } = following;
    const safety = res.safetyBackup;
    const skipped = res.skipped.map((s) => s.user);
    const follow = async () => {
      for (;;) {
        const p = restoreProgress(res.transfers, await transfersNow());
        if (gone) return;
        if (p.state === "running") {
          setRows((r) => ({
            ...r,
            [titleId]: {
              state: "restoring",
              done: p.done,
              total: p.total,
              bytesDone: p.bytesDone,
              bytesTotal: p.bytesTotal,
            },
          }));
          await wait(RESTORE_POLL_MS);
          if (gone) return;
          continue;
        }
        if (p.state === "done") {
          setRows((r) => ({
            ...r,
            [titleId]: { state: "restored", safety, skipped },
          }));
          void load();
        } else {
          // A save left alone on purpose says so in the app's words.
          const known = [
            ...(p.reasons.includes("game_running") ? [tr("saves_restore_game_running")] : []),
            ...(p.reasons.includes("save_changed") ? [tr("err_save_changed")] : []),
          ];
          const why = known.length ? ` ${known.join(" ")}` : p.errors.length ? ` (${p.errors.join("; ")})` : "";
          setRows((r) => ({
            ...r,
            [titleId]: {
              state: "error",
              text: tr("saves_restore_failed") + why,
              safety,
              skipped,
            },
          }));
        }
        return;
      }
    };
    follow()
      .catch((e: unknown) => {
        if (gone) return;
        setRows((r) => ({ ...r, [titleId]: { state: "error", text: restoreError(tr, e), safety, skipped } }));
      })
      .finally(() => {
        if (gone) return;
        setFollowing(null);
        setRunning(false);
      });
    return () => {
      gone = true;
    };
  }, [following, load, tr]);

  return (
    <>
    {question}
    <CutOffNotice
      items={only ? cutOff.filter((c) => c.titleId === only) : cutOff}
      nameOf={(id) => games.get(id)?.name ?? id}
      userName={userName}
      ps4Of={(c) => (madeElsewhere({ console: c.console }, addr, undefined) ? madeOnLabel({ console: c.console }, consoles) : "")}
      onVersions={setVersionsOf}
    />
    <Card
      title={
        only
          ? tr("nav_saves")
          : list.state === "ok"
          ? tr("saves_count", { count: groups.length })
          : tr("saves_list")
      }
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
          {!only && (
            <Button
              variant="primary"
              onClick={() => void run(shown.map((g) => g.titleId))}
              disabled={running || shown.length === 0}
            >
              <HardDriveDownload className="h-4 w-4" aria-hidden />
              {tr("saves_backup_all")}
            </Button>
          )}
        </>
      }
    >
      {backupDir && groups.length > 0 && (
        <p className="mb-3 text-sm break-words text-[var(--color-muted)]" data-testid="saves-goes-to">
          {tr("saves_goes_to", { folder: backupDir }, `Backups go to ${backupDir}. Change it under Automatic backups.`)}
        </p>
      )}
      {summary && (
        <p role="status" className="mb-3 text-sm">
          {summary}
        </p>
      )}
      {pickError && (
        <div className="mb-3">
          <ErrorCard words={pickError} onDismiss={() => setPickError(null)} />
        </div>
      )}

      {list.state === "loading" && (
        <p className="flex items-center gap-2 text-sm text-[var(--color-muted)]">
          <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
          {tr("saves_reading")}
        </p>
      )}
      {list.state === "error" && (
        <ErrorCard
          error={list.error}
          onRetry={() => void load()}
          retrying={busy}
          action={
            list.connection ? (
              <Link
                to="/connection"
                className="text-sm font-medium text-[var(--color-accent-bright)] underline-offset-2 hover:underline"
              >
                {tr("open_connection")}
              </Link>
            ) : undefined
          }
        />
      )}
      {list.state === "ok" && groups.length === 0 && (
        <EmptyState icon={Gamepad2} title={tr(only ? "game_no_saves" : "saves_empty")} body={tr("saves_empty_hint")} />
      )}

      {!only && (groups.length > 1 || owners.length > 1 || query !== "") && (
        <div className="mb-2 flex flex-wrap items-center gap-2">
          <label className="relative min-w-48 flex-1">
            <span className="sr-only">{tr("games_search")}</span>
            <Search className="pointer-events-none absolute start-3.5 top-1/2 h-4 w-4 -translate-y-1/2 text-[var(--color-muted)]" aria-hidden />
            <input
              type="search"
              className="min-h-10 w-full rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] ps-10 pe-4 text-sm placeholder:text-[var(--color-muted)]"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={tr("games_search")}
            />
          </label>
          {owners.length > 1 && (
            <select
              className="min-h-10 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 text-sm phone:min-w-0 phone:flex-1 phone:basis-24"
              value={user}
              onChange={(e) => setUser(e.target.value)}
              aria-label={tr("cbackup_step_users")}
            >
              <option value="">{tr("saves_user_all")}</option>
              {owners.map((o) => (
                <option key={o} value={o}>
                  {userName(o)}
                </option>
              ))}
            </select>
          )}
          <select
            className="min-h-10 rounded-full border border-[var(--glass-edge)] bg-[var(--color-surface-raised)] px-3 text-sm phone:min-w-0 phone:flex-1 phone:basis-24"
            value={order}
            onChange={(e) => {
              const o = e.target.value as SaveOrder;
              setOrder(o);
              safeSetItem(ORDER_KEY, o);
            }}
            aria-label={tr("saves_sort")}
          >
            <option value="recent">{tr("saves_sort_recent")}</option>
            <option value="name">{tr("saves_sort_name")}</option>
            <option value="size">{tr("saves_sort_size")}</option>
          </select>
        </div>
      )}
      {groups.length > 0 && shown.length === 0 && (
        <p className="text-sm text-[var(--color-muted)]">{tr("games_no_match")}</p>
      )}
      {shown.length > 0 && (
        <ul className="flex flex-col divide-y divide-[var(--color-border)]">
          {shown.map((g) => (
            <SaveRow
              key={g.titleId}
              addr={addr}
              group={g}
              game={games.get(g.titleId)}
              row={rows[g.titleId]}
              backedUp={backedUp === null ? undefined : (backedUp.get(g.titleId) ?? 0)}
              userName={userName}
              disabled={running}
              onBackUp={() => void run([g.titleId])}
              onRestore={() => setVersionsOf(g.titleId)}
            />
          ))}
        </ul>
      )}
      {versionsOf && (
        <VersionsDialog
          titleId={versionsOf}
          name={games.get(versionsOf)?.name ?? versionsOf}
          onClose={() => {
            setVersionsOf(null);
            loadBackups();
          }}
          onRestore={(folder, from) => {
            setAsk({ titleId: versionsOf, name: games.get(versionsOf)?.name ?? versionsOf, users: usersWith(versionsOf), folder, from });
            setVersionsOf(null);
          }}
          onOtherFolder={
            isDesktopApp() && !canPickFolder()
              ? undefined
              : () => {
                  setVersionsOf(null);
                  void askOtherFolder(versionsOf);
                }
          }
        />
      )}
      {ask && (
        <RestoreDialog
          ask={ask}
          ps4={ps4Label}
          otherPs4={(folder) => {
            const from = ask.from ?? backups.find((b) => b.folder === folder);
            return from && madeElsewhere(from, addr, ps4IdAt(backups, addr)) ? madeOnLabel(from, consoles) : null;
          }}
          notActivated={notActivatedIn(users, ask.users)}
          userName={userName}
          onCancel={() => setAsk(null)}
          onConfirm={(folder) => void restore(ask.titleId, folder)}
        />
      )}
    </Card>
    {list.state === "error" && <OfflineBackups only={only} />}
    {/* A reset PS4, a new one, or a game removed with its saves: its backups are not lost. */}
    {list.state === "ok" && <OfflineBackups only={only} onPs4={groups.map((g) => g.titleId)} nameOf={(id) => games.get(id)?.name ?? id} />}
    </>
  );
}

/** A save's buttons on a phone share its width: words only, on one line. */
const PHONE_ACTION = "phone:flex-auto phone:px-2!";

function SaveRow({
  addr,
  group,
  game,
  row,
  backedUp,
  userName,
  disabled,
  onBackUp,
  onRestore,
}: {
  addr: string;
  group: SaveGroup;
  game?: Game;
  row?: RowState;
  /** When it was last backed up: 0 for never, left out while not known. */
  backedUp?: number;
  /** A user folder as the person knows it. */
  userName: (folder: string) => string;
  disabled: boolean;
  onBackUp: () => void;
  /** Lists the game's backups, to put one back. */
  onRestore: () => void;
}) {
  const tr = useTr();
  const name = game?.name ?? group.titleId;
  const lang = useLangStore((s) => s.lang);
  const changed = (s: number, what: "date" | "datetime" = "datetime") => tr("saves_changed", { when: formatDate(s * 1000, what, lang) });
  const multiUser = new Set(group.saves.map((s) => s.user)).size > 1;
  return (
    <li className="flex flex-col gap-2 py-3 phone:gap-1 phone:py-2" data-testid="save-row">
      {/* The buttons go under the name where they do not fit beside it, instead of squeezing it to
          one letter a line. On a phone they share one line there, under the icon too. */}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
        <TitleIcon addr={addr} titleId={group.titleId} name={name} />
        <div className="min-w-0 flex-[1_1_10rem]">
          {/* plaintext: a long Latin name is cut at its end in Arabic and Persian too. */}
          <p className="truncate text-sm font-medium [unicode-bidi:plaintext] rtl:text-right" title={name}>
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
            {group.changed !== undefined && (
              <>
                {" · "}
                {/* A phone has no room for the time: Show the saves has it. */}
                <span className="phone:hidden">{changed(group.changed)}</span>
                <span className="roomy:hidden">{changed(group.changed, "date")}</span>
              </>
            )}
          </p>
          {backedUp !== undefined && (
            <p className="text-xs text-[var(--color-muted)]" data-testid="save-backed-up">
              {backedUp > 0 ? tr("saves_backed_up_ago", { when: formatAgo(backedUp, lang) }) : tr("saves_not_backed_up")}
            </p>
          )}
        </div>
        <div className="flex flex-wrap items-center gap-2 phone:w-full phone:flex-nowrap" data-save-actions>
          <Button onClick={onBackUp} disabled={disabled} className={PHONE_ACTION}>
            {row?.state === "working" ? (
              <Loader2 className="h-4 w-4 shrink-0 animate-spin" aria-hidden />
            ) : (
              <HardDriveDownload className="h-4 w-4 phone:hidden" aria-hidden />
            )}
            {row?.state === "working"
              ? tr("saves_backing_up")
              : tr("saves_backup")}
          </Button>
          <Button onClick={onRestore} disabled={disabled} title={tr("versions_open_hint")} className={PHONE_ACTION}>
            {row?.state === "restoring" ? (
              <Loader2 className="h-4 w-4 shrink-0 animate-spin" aria-hidden />
            ) : (
              <ArchiveRestore className="h-4 w-4 phone:hidden" aria-hidden />
            )}
            {row?.state === "restoring"
              ? tr("saves_restoring")
              : tr("saves_restore")}
          </Button>
          <ShareSave addr={addr} titleId={group.titleId} name={name} disabled={disabled} />
        </div>
      </div>

      {group.saves.length > 0 && (
        <details className="ms-13 text-sm">
          <summary className="cursor-pointer text-[var(--color-muted)]">
            {tr("saves_details")}
          </summary>
          <ul className="mt-1 flex flex-col gap-0.5">
            {group.saves.map((s) => (
              <li
                key={`${s.user}/${s.name}`}
                className="flex flex-wrap items-baseline gap-2"
              >
                <span className="font-mono" dir="ltr">
                  {s.name}
                </span>
                {multiUser && (
                  <span className="text-xs text-[var(--color-muted)]">
                    {tr("saves_user", { user: userName(s.user) })}
                  </span>
                )}
                <span className="text-xs text-[var(--color-muted)]" dir="ltr">
                  {formatBytes(s.size)}
                </span>
                {s.mtime !== undefined && (
                  <span className="text-xs text-[var(--color-muted)]">{changed(s.mtime)}</span>
                )}
                {!s.complete && (
                  <span className="text-xs text-[var(--color-warn)]">
                    {tr("saves_incomplete")}
                  </span>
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
          {canShowInFolder() && row.folder && (
            <Button
              variant="ghost"
              onClick={() =>
                void showInFolder(row.folder).catch(() => undefined)
              }
            >
              <FolderOpen className="h-4 w-4" aria-hidden />
              {tr("saves_open_folder")}
            </Button>
          )}
        </div>
      )}
      {row?.state === "working" && row.progress && row.progress.filesTotal > 0 && (
        <SaveProgress
          id={`backup-${group.titleId}`}
          label={tr("saves_backup_progress", {
            done: row.progress.filesDone,
            total: row.progress.filesTotal,
          })}
          bytesDone={row.progress.bytesDone}
          bytesTotal={row.progress.bytesTotal}
        />
      )}
      {row?.state === "restoring" && row.total > 0 && (
        <SaveProgress
          id={`restore-${group.titleId}`}
          label={tr("saves_restore_progress", { done: row.done, total: row.total })}
          bytesDone={row.bytesDone ?? 0}
          bytesTotal={row.bytesTotal ?? 0}
        />
      )}
      {row?.state === "restored" && (
        <p role="status" className="ms-13 text-sm text-[var(--color-good)]">
          {tr("saves_restored", { folder: row.safety })}
        </p>
      )}
      {row?.state === "error" && (
        <p role="alert" className="ms-13 text-sm text-[var(--color-bad)]">
          {row.text}
        </p>
      )}
      {row?.state === "error" && row.safety && (
        <p className="ms-13 text-sm">
          {tr("saves_restore_kept", { folder: row.safety })}
        </p>
      )}
      {(row?.state === "restored" || row?.state === "error") &&
        row.skipped?.map((user) => (
          <p key={user} className="ms-13 text-sm text-[var(--color-warn)]">
            {tr("saves_restore_skipped", { user: userName(user) })}
          </p>
        ))}
      {(row?.state === "restored" || row?.state === "error") &&
        row.safety &&
        canShowInFolder() && (
          <div className="ms-13">
            <Button
              variant="ghost"
              onClick={() =>
                void showInFolder(row.safety ?? "").catch(() => undefined)
              }
            >
              <FolderOpen className="h-4 w-4" aria-hidden />
              {tr("saves_show_in_folder")}
            </Button>
          </div>
        )}
    </li>
  );
}

/** A backup's or restore's line: files done, bytes done of all, speed and time left, and a bar. */
function SaveProgress({
  id,
  label,
  bytesDone,
  bytesTotal,
}: {
  id: string;
  label: string;
  bytesDone: number;
  bytesTotal: number;
}) {
  const tr = useTr();
  const pct = bytesTotal > 0 ? Math.min(100, Math.round((bytesDone / bytesTotal) * 100)) : null;
  return (
    <div className="ms-13 flex flex-col gap-1" data-testid="save-progress">
      <p role="status" className="text-sm text-[var(--color-muted)]">
        {label}
        {bytesTotal > 0 && (
          <>
            {" · "}
            <span dir="ltr">
              {tr("saves_bytes_of", {
                done: formatBytes(bytesDone),
                total: formatBytes(bytesTotal),
              })}
            </span>
          </>
        )}
        <RateFigures id={id} done={bytesDone} total={bytesTotal} prefix=" · " />
      </p>
      <ProgressBar value={pct} label={label} />
    </div>
  );
}

/** "Put this backup's saves back?": names the game and the backup. In a browser the backup's
 *  folder is typed here (a path on the computer running the app). */
function RestoreDialog({
  ask,
  ps4,
  otherPs4,
  notActivated,
  userName,
  onCancel,
  onConfirm,
}: {
  ask: RestoreAsk;
  /** The PS4 the saves go to, as the person knows it: its name and address. */
  ps4: string;
  /** The PS4 the backup in this folder was made on, when it is not that one; else null. */
  otherPs4: (folder: string) => string | null;
  /** Those of `ask.users` who are not activated. */
  notActivated: Ps4User[];
  /** A user folder as the person knows it. */
  userName: (folder: string) => string;
  onCancel: () => void;
  onConfirm: (folder: string) => void;
}) {
  const tr = useTr();
  const [folder, setFolder] = useState(ask.folder);
  const label =
    ask.name === ask.titleId ? ask.titleId : `${ask.name} (${ask.titleId})`;
  const ready = folder.trim() !== "";
  const other = otherPs4(folder.trim());
  return (
    <Dialog title={tr("saves_restore_title")} onClose={onCancel}>
      <form
        className="flex flex-col gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          if (ready) onConfirm(folder.trim());
        }}
      >
        <p className="text-sm">
          {tr("saves_restore_confirm_on", { name: label, ps4 })}
        </p>
        {ask.users.length > 0 && (
          <p className="text-sm" data-testid="restore-whose">
            {tr("saves_restore_whose", { users: ask.users.map((user) => tr("saves_user", { user: userName(user) })).join(", ") })}
          </p>
        )}
        {other && (
          <Callout tone="error" title={tr("saves_restore_other_title", { other })}>
            {tr("saves_restore_other_body", { other, ps4 })}
          </Callout>
        )}
        {/* A user's own backup goes back as it was: said only of saves made elsewhere. */}
        {other && <NotActivatedNote users={notActivated} />}
        <Callout tone="warn" title={tr("saves_restore_replaced")}>
          {tr("saves_restore_close_game")}
        </Callout>
        {ask.folder ? (
          <p className="text-sm break-all">
            {tr("saves_restore_from")}{" "}
            <span className="font-mono" dir="ltr">
              {ask.folder}
            </span>
          </p>
        ) : (
          <label className="flex flex-col gap-1 text-sm">
            {tr("saves_restore_path")}
            <input
              className="min-h-10 w-full rounded-[var(--radius-field)] border border-[var(--color-border)] bg-[var(--color-surface)] px-3 text-sm"
              value={folder}
              onChange={(e) => setFolder(e.target.value)}
              autoComplete="off"
              spellCheck={false}
              dir="ltr"
            />
          </label>
        )}
        {!ask.folder && (
          <div>
            <BrowseEngine kind="folder" onPick={setFolder} />
          </div>
        )}
        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" onClick={onCancel}>
            {tr("cancel")}
          </Button>
          <Button type="submit" variant="danger" disabled={!ready}>
            {tr("saves_restore_yes")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** The game's icon, or its initials when it has none. */
function TitleIcon({
  addr,
  titleId,
  name,
}: {
  addr: string;
  titleId: string;
  name: string;
}) {
  const [failed, setFailed] = useState(false);
  const box =
    "h-10 w-10 shrink-0 overflow-hidden rounded-[var(--radius-field)] bg-[var(--color-surface-3)]";
  if (failed) {
    return (
      <span
        className={clsx(
          box,
          "flex items-center justify-center text-xs font-semibold text-[var(--color-muted)]",
        )}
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
