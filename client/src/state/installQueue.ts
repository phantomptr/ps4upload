/**
 * The install list every screen shares, and the runner that works through it: one package at a
 * time, in order, the status asked every 2 s. The runner lives outside the screens, so leaving
 * the Install screen doesn't stop it. The list itself is pure (lib/install.ts).
 */
import { create } from "zustand";
import {
  EngineError,
  installFromConsole,
  installStatus,
  listGames,
  streamInstall,
  uninstall,
} from "../api/engine";
import { logAction } from "../lib/appLog";
import { watchInstallCopies } from "../lib/pickedFiles";
import { explainError, explainInstallCode } from "../lib/errorText";
import { useActivity } from "./activity";
import { tr } from "./lang";
import { isPackageLink,
  installReducer,
  newItems,
  nextToRun,
  startFailure,
  toProblem,
  type InstallAction,
  type InstallItem,
  type InstallProblem,
  type InstallSource,
} from "../lib/install";

const POLL_MS = 2000;

/** A failed uninstall before an install: ours, then why (the PS4's code in words when it sent
 *  one). */
function uninstallProblem(e: unknown): InstallProblem {
  const why =
    e instanceof EngineError && e.reason === "refused" && e.code
      ? explainInstallCode(e.code)
      : explainError(e);
  // The code's own sentence when it is one we know; the generic one already says the code.
  return toProblem(
    { key: "install_err_uninstall", details: why.details || (e instanceof Error ? e.message : "") },
    why.params ? undefined : why.key,
  );
}

interface InstallQueueStore {
  items: InstallItem[];
  /** Goes up after a package finished and the games list was read again (Games reloads). */
  gamesChanged: number;
  dispatch: (action: InstallAction) => void;
  /** Adds the packages at the end of the list and starts the list if it was idle. */
  add: (addr: string, source: InstallSource, paths: string[]) => void;
  remove: (id: string) => void;
  clearFinished: () => void;
  /** Uninstall the title, then install the package again (after the person confirmed). */
  reinstall: (id: string) => void;
}

export const useInstallQueue = create<InstallQueueStore>((set, get) => ({
  items: [],
  gamesChanged: 0,
  dispatch: (action) =>
    set((s) => ({ items: installReducer({ items: s.items }, action).items })),
  add: (addr, source, paths) => {
    if (paths.length === 0) return;
    get().dispatch({ type: "add", items: newItems(addr, source, paths) });
    logAction(`install: ${paths.length} package(s) added (${source})`);
    void pump();
  },
  remove: (id) => get().dispatch({ type: "remove", id }),
  clearFinished: () => get().dispatch({ type: "clear_finished" }),
  reinstall: (id) => {
    get().dispatch({ type: "reinstall", id });
    void pump();
  },
}));

/** An install problem in words, for the history. */
function problemWords(p: InstallProblem): string {
  return [tr(p.key, p.params), p.also ? tr(p.also) : ""].filter(Boolean).join(" ");
}

// A package picked on a phone was copied into the app: the copy goes once it is installed or off
// the list.
watchInstallCopies((cb) => useInstallQueue.subscribe(cb));

const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

function current(id: string): InstallItem | undefined {
  return useInstallQueue.getState().items.find((i) => i.id === id);
}

let pumping = false;

async function pump(): Promise<void> {
  if (pumping) return;
  pumping = true;
  try {
    for (;;) {
      const next = nextToRun(useInstallQueue.getState().items);
      if (!next) return;
      await runOne(next);
    }
  } finally {
    pumping = false;
  }
}

async function runOne(item: InstallItem): Promise<void> {
  const { dispatch } = useInstallQueue.getState();
  const id = item.id;

  if (item.reinstall && item.titleId) {
    dispatch({ type: "uninstalling", id });
    logAction(`install: uninstall ${item.titleId} to install it again`);
    try {
      await uninstall(item.addr, item.titleId, "game");
    } catch (e) {
      // Already gone is what we wanted.
      if (!(e instanceof EngineError && e.reason === "not_found")) {
        dispatch({
          type: "failed",
          id,
          problem: uninstallProblem(e),
        });
        return;
      }
    }
  }

  dispatch({ type: "starting", id });
  logAction(`install: start ${item.name} (${item.source})`);
  const activity = useActivity.getState();
  const kind = item.source === "computer" ? (isPackageLink(item.path) ? "install_link" : "install") : "install_file";
  const act = activity.start(kind, item.name, {
    addr: item.addr,
    detail: item.path,
    totalBytes: item.size || undefined,
  });
  let task: string;
  try {
    const info =
      item.source === "computer"
        ? await streamInstall(item.addr, item.path)
        : await installFromConsole(item.addr, item.path);
    task = info.task;
    dispatch({ type: "started", id, info });
  } catch (e) {
    const r = startFailure(e);
    if (r === "already")
      dispatch({
        type: "already",
        id,
        titleId: e instanceof EngineError ? e.titleId : undefined,
      });
    else dispatch({ type: "failed", id, problem: r });
    activity.finish(act, "failed", {
      error: r === "already" ? tr("install_state_already") : problemWords(r),
    });
    logAction(
      `install: ${item.name}: ${r === "already" ? "already installed" : r.key}`,
    );
    return;
  }

  for (;;) {
    await sleep(POLL_MS);
    if (current(id)?.state !== "installing") break;
    try {
      const status = await installStatus(item.addr, task);
      dispatch({ type: "progress", id, status });
      if (status.length > 0) activity.update(act, { bytes: status.transferred, totalBytes: status.length });
    } catch (e) {
      dispatch({
        type: "poll_failed",
        id,
        problem: toProblem(explainError(e)),
      });
    }
  }

  const end = current(id);
  logAction(`install: ${item.name}: ${end?.state ?? "removed"}`);
  if (end?.state === "done") activity.finish(act, "done", { totalBytes: end.size || end.length || undefined });
  else if (end?.state === "failed")
    activity.finish(act, "failed", { error: end.problem ? problemWords(end.problem) : undefined });
  else activity.finish(act, "stopped");
  if (end?.state === "done") {
    // The Games screen shows it without a manual refresh.
    void listGames(item.addr, true)
      .then(() =>
        useInstallQueue.setState((s) => ({ gamesChanged: s.gamesChanged + 1 })),
      )
      .catch(() => {
        // The list is read again the next time Games opens.
      });
  }
}
