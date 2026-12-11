import { useCallback, useRef, useState, type ReactNode } from "react";

import { getRunningApp, launchApp, stopApp } from "../api/engine";
import { useConfirm } from "../components/ConfirmDialog";
import { useTr } from "../state/lang";
import { pushNotice } from "../state/toasts";
import { logAction } from "./appLog";
import { errorText } from "./errorText";
import { closeRunningGameFirst, type RunningGame } from "./launchSwap";

/** How long a just-launched title stays "Starting…" while it is awaited, and how often the PS4 is
 *  asked. A first launch (just installed, cold cache) is slow, so this is generous; running out
 *  never fails the launch or touches the game. */
const LAUNCH_CONFIRM_TIMEOUT_MS = 90_000;
const LAUNCH_CONFIRM_POLL_MS = 2_000;

/** A game to start or close: its title ID and the name to show. */
export interface LaunchTarget {
  titleId: string;
  titleName: string;
}

const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

async function runningOn(addr: string): Promise<RunningGame | null> {
  const a = await getRunningApp(addr, { quiet: true });
  return a.running ? { titleId: a.titleId ?? null } : null;
}

/**
 * Play and Close game for a PS4, one implementation for every place that offers them (Games, the
 * game page, Play):
 *
 * - Play closes a running game first with the user's say-so, launches, then waits (read-only) for
 *   the title before saying "Now playing"; a slow start is reported as such, never as a failure.
 * - Close game asks first.
 *
 * Both work only with Settings › Experimental › "Launch and close games" on: the engine refuses
 * them otherwise, and the refusal says so. `dialogs` must be rendered by the caller.
 */
export function useGameLaunch(
  addr: string | null | undefined,
  opts: {
    /** The name of another title, for "close X first?" (by title ID). */
    nameOf?: (titleId: string) => string;
  } = {},
): {
  launchingId: string | null;
  stoppingId: string | null;
  launch: (t: LaunchTarget) => Promise<void>;
  stop: (t: LaunchTarget) => Promise<void>;
  dialogs: ReactNode;
} {
  const tr = useTr();
  const { confirm, dialog } = useConfirm();
  const [launchingId, setLaunchingId] = useState<string | null>(null);
  const [stoppingId, setStoppingId] = useState<string | null>(null);
  const busy = useRef(false);
  const { nameOf } = opts;

  const launch = useCallback(
    async (t: LaunchTarget) => {
      if (!addr || busy.current) return;
      busy.current = true;
      setLaunchingId(t.titleId);
      try {
        let other = "";
        const way = await closeRunningGameFirst(t.titleId, {
          running: () => runningOn(addr),
          confirm: (o) => {
            other = o.titleId ? (nameOf?.(o.titleId) ?? o.titleId) : tr("home_game_running");
            return confirm(
              o.titleId
                ? {
                    title: tr("installed_swap_confirm_title", { other }, "Close {other} first?"),
                    message: tr(
                      "installed_swap_confirm_body",
                      { other, name: t.titleName },
                      "{other} is running, and the PS4 runs one game at a time. Close it and start {name}? Any unsaved progress in {other} will be lost.",
                    ),
                    confirmLabel: tr("installed_swap_confirm_ok", undefined, "Close and start"),
                    destructive: true,
                  }
                : { title: tr("games_stop_confirm"), confirmLabel: tr("installed_swap_confirm_ok", undefined, "Close and start"), destructive: true },
            );
          },
          close: async () => {
            logAction("games: close the running game");
            await stopApp(addr);
            return true;
          },
          sleep,
        });
        if (way === "cancelled") return;
        if (way === "close_failed") {
          pushNotice(
            "critical",
            tr(
              "installed_swap_close_failed",
              { other, name: t.titleName },
              "{other} is still running and could not be closed, so {name} was not started. Close it on the PS4 and press Play again.",
            ),
          );
          return;
        }
        let confirmed = way === "running";
        if (!confirmed) {
          logAction(`games: launch ${t.titleId}`);
          await launchApp(addr, t.titleId);
          // The PS4 took the launch, which is not yet that the game runs: wait until it does.
          const deadline = Date.now() + LAUNCH_CONFIRM_TIMEOUT_MS;
          while (!confirmed && Date.now() < deadline) {
            await sleep(LAUNCH_CONFIRM_POLL_MS);
            // The console is busy while the game starts: a read that fails is waited out.
            const now = await runningOn(addr).catch(() => null);
            confirmed = !!now && (now.titleId === null || now.titleId === t.titleId);
          }
        }
        if (confirmed) pushNotice("success", `${t.titleName}: ${tr("installed_now_playing", undefined, "Now playing")}`);
        else
          pushNotice(
            "info",
            `${t.titleName}: ${tr(
              "installed_launch_slow",
              undefined,
              "Launch sent — first starts can take a while. Give it a moment and check your PS4.",
            )}`,
          );
      } catch (e) {
        pushNotice("critical", `${t.titleName}: ${errorText(tr, e)}`);
      } finally {
        busy.current = false;
        setLaunchingId(null);
      }
    },
    [addr, confirm, nameOf, tr],
  );

  const stop = useCallback(
    async (t: LaunchTarget) => {
      if (!addr || busy.current) return;
      const ok = await confirm({
        title: tr("games_stop"),
        message: tr("games_stop_confirm"),
        confirmLabel: tr("games_stop_yes"),
        destructive: true,
      });
      if (!ok) return;
      busy.current = true;
      setStoppingId(t.titleId);
      logAction("games: close the running game");
      try {
        await stopApp(addr);
        pushNotice("info", `${t.titleName}: ${tr("games_stopped")}`);
      } catch (e) {
        pushNotice("critical", `${t.titleName}: ${errorText(tr, e)}`);
      } finally {
        busy.current = false;
        setStoppingId(null);
      }
    },
    [addr, confirm, tr],
  );

  return { launchingId, stoppingId, launch, stop, dialogs: dialog };
}
