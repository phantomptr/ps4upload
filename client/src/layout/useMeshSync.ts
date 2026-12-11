import { useEffect } from "react";
import { meshMyName } from "../api/mesh";
import { isDesktopApp } from "../lib/desktop";
import { syncId } from "../lib/meshShare";
import { dailyBackup } from "../lib/settingsBackup";
import { busyOn } from "../lib/stopHelper";
import { useActivity } from "../state/activity";
import { useConsolesStore } from "../state/consoles";
import { useConsoleRuntime } from "../state/consoleStatus";
import { useTr } from "../state/lang";
import { deviceName, meshFor, onMeshEvent, pollMesh, presenceItems, publishPresence } from "../state/mesh";
import { pushNotice } from "../state/toasts";

/** How often the devices of the PS4 on show are read while the window shows. */
export const MESH_POLL_MS = 4_000;
/** The same while data moves to it: every call then costs the transfer speed. */
export const MESH_BUSY_MS = 30_000;

/** The daily settings backup is looked at this often (it runs once a day; lib/settingsBackup). */
const BACKUP_CHECK_MS = 60 * 60 * 1000;

/** How a backup names the app that made it: a browser says so (several share the engine's name). */
export async function backupLabel(): Promise<string> {
  const name = (await meshMyName({ quiet: true }).catch(() => "")) || "PS4Upload";
  return isDesktopApp() ? name : `${name} (browser)`;
}

/**
 * The devices that share a PS4, app-wide: reads the ones of the PS4 on show, tells the PS4 what
 * this window is doing there (even in the background: an upload goes on), and says when another
 * device connects for the first time or restarts the helper. Nothing with an older helper.
 */
export function useMeshSync(): void {
  const tr = useTr();
  const addr = useConsolesStore((s) => s.selected);
  const up = useConsoleRuntime(addr).light === "up";

  useEffect(() => {
    if (!addr || !up) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let lastRead = 0;
    let working = "";
    let sentAt = 0;
    const tick = async () => {
      const entries = useActivity.getState().entries;
      const busy = busyOn(entries, addr);
      const due = !busy || Date.now() - lastRead >= MESH_BUSY_MS;
      if (document.visibilityState !== "hidden" && due) {
        lastRead = Date.now();
        await pollMesh(addr);
      }
      const items = presenceItems(entries, addr);
      // While data moves only a change of work is worth a call, not each percent.
      const work = JSON.stringify(items.map((i) => [i.kind, i.title]));
      if (!busy || work !== working || Date.now() - sentAt >= MESH_BUSY_MS) {
        working = work;
        sentAt = Date.now();
        await publishPresence(addr, items);
      }
      if (!stopped) timer = setTimeout(() => void tick(), MESH_POLL_MS);
    };
    void tick();
    const onVisible = () => {
      if (document.visibilityState !== "hidden") void pollMesh(addr);
    };
    document.addEventListener("visibilitychange", onVisible);
    return () => {
      stopped = true;
      clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisible);
    };
  }, [addr, up]);

  // The daily settings backup: to the engine, and to the PS4 on show. The first look waits a
  // minute, so a start is not slowed.
  useEffect(() => {
    const run = async () => {
      const shown = useConsolesStore.getState().selected;
      const ok = !!shown && meshFor(shown).supported === true;
      await dailyBackup(ok ? shown : null, syncId(), await backupLabel());
    };
    const first = setTimeout(() => void run(), 60_000);
    const every = setInterval(() => void run(), BACKUP_CHECK_MS);
    return () => {
      clearTimeout(first);
      clearInterval(every);
    };
  }, []);

  useEffect(
    () =>
      onMeshEvent((_addr, e, state) => {
        const by = state.devices.find((d) => d.id === e.by);
        const name = by ? deviceName(by) : tr("mesh_another_device");
        if (e.kind === "restart") pushNotice("warn", tr("mesh_ev_restart", { name }));
        else if (e.kind === "joined") pushNotice("info", tr("mesh_ev_joined", { name }));
        else if (e.kind === "takeover" && e.text) pushNotice("warn", e.text);
      }),
    [tr],
  );
}
