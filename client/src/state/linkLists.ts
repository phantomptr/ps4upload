/**
 * The engine's lists of download links, for every screen: the card on Upload & Install, and a
 * running one among the running jobs (the bar at the bottom, Activity) like an upload. The engine
 * works through them by itself, whoever started them; an entry here only shows one.
 */
import { create } from "zustand";
import { cancelLinkList, getLinkLists, type LinkList } from "../api/archiveLinks";
import { hostOf } from "../lib/addr";
import { anyActive, listEnd, listProgress } from "../lib/linkLists";
import { setStopper, useActivity } from "./activity";
import { tr } from "./lang";

const IDLE_MS = 15_000;
const RUNNING_MS = 2_000;
const PREFIX = "links:";

export const useLinkLists = create<{ lists: LinkList[] }>(() => ({ lists: [] }));

/** The lists of the PS4 at `addr`. */
export function listsOf(lists: readonly LinkList[], addr: string): LinkList[] {
  const host = hostOf(addr).toLowerCase();
  return lists.filter((l) => l.console === host);
}

/** One entry per list that runs, ended with it. One that only waits for its PS4 is no running job.
 *  Exported for tests. */
export function noteLinkLists(lists: readonly LinkList[]): void {
  const activity = useActivity.getState();
  const shown = activity.entries.filter((e) => e.engineRun?.startsWith(PREFIX) && e.outcome === "running");
  for (const entry of shown) {
    const list = lists.find((l) => PREFIX + l.id === entry.engineRun);
    if (list?.state === "running") continue;
    const end = list && listEnd(list);
    if (end) activity.finish(entry.id, end.outcome, end.errorKey ? { errorKey: end.errorKey } : {});
    else activity.drop(entry.id);
  }
  for (const list of lists.filter((l) => l.state === "running")) {
    const now = listProgress(list);
    const label = now.name || tr("linklist_name", { count: list.links.length });
    const progress = { label, bytes: now.done, totalBytes: now.total };
    const was = shown.find((e) => e.engineRun === PREFIX + list.id);
    if (was) {
      activity.update(was.id, progress);
      continue;
    }
    const id = activity.start("link_list", label, { addr: list.console, engineRun: PREFIX + list.id, bytes: now.done, totalBytes: now.total });
    setStopper(id, () => void cancelLinkList(list.id).then(refreshLinkLists, () => undefined));
  }
}

/** Reads the lists now. What was known stays when the engine does not answer. */
export async function refreshLinkLists(): Promise<void> {
  try {
    const lists = await getLinkLists(undefined, { quiet: true });
    useLinkLists.setState({ lists });
    noteLinkLists(lists);
  } catch {
    // Asked again in a moment.
  }
}

let started = false;

/** Looks every 15 s, every 2 s while one runs, and not at all in a hidden window without one. */
export function startLinkListsWatch(): void {
  if (started || typeof window === "undefined") return;
  started = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const plan = () => {
    clearTimeout(timer);
    timer = setTimeout(() => void look(), anyActive(useLinkLists.getState().lists) ? RUNNING_MS : IDLE_MS);
  };
  const look = async () => {
    const running = anyActive(useLinkLists.getState().lists);
    if (running || document.visibilityState !== "hidden") await refreshLinkLists();
    plan();
  };
  // One started from the card is followed at once.
  useLinkLists.subscribe((s, was) => {
    if (anyActive(s.lists) !== anyActive(was.lists)) plan();
  });
  void look();
}
