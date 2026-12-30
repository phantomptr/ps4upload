/**
 * What each task of the Ask bar does on a PS4 (lib/ask/understand.ts finds the task). This is the
 * part an app fills in for its own console: the calls and the texts. Nothing here runs by itself:
 * a question is answered, everything else waits for the card's button.
 */
import { freeSpace, getRunningApp, getTemps, listTransfers, pauseQueueItem, pauseTransfer, powerControl, resumeQueueItem, resumeTransfer, runAutoBackup } from "../../api/engine";
import { rpWake } from "../../api/remotePlay";
import type { AskKind } from "../../lib/ask/understand";
import { formatBytes } from "../../lib/format";
import { queuePlan } from "../../lib/queueControls";
import { tempsText } from "../../lib/useTemps";
import { pollActivityNow } from "../../state/activity";
import { sendHelperTo } from "../../state/helperSend";
import { useInstallQueue } from "../../state/installQueue";
import type { Translator } from "../../state/lang";

export interface AskAbout {
  tr: Translator;
  /** Opens a page about this PS4 (which is picked first). */
  navigate: (to: string) => void;
  /** The PS4 it is about. */
  addr: string;
  name: string;
  game: { id: string; name: string } | null;
}

export interface AskTask {
  /** The task as a sentence: "Wake Living room". */
  title: string;
  /** What will happen, or what it needs. */
  body?: string;
  /** The button. */
  go: string;
  danger?: boolean;
  /** Asked once more in the card before it runs. */
  sure?: boolean;
  /** Opens a page where the rest happens: the bar closes. */
  leaves?: boolean;
  /** Runs it; what to say when it is done. */
  run: () => Promise<string | null>;
}

/** What runs and waits for the PS4 at `addr` now. */
async function planOf(addr: string) {
  return queuePlan(useInstallQueue.getState().queue, await listTransfers({ quiet: true }), addr);
}

/** The task's card; null when it can't be offered (a game's task without the game). */
export function taskFor(kind: AskKind, a: AskAbout): AskTask | null {
  const { tr, addr, name, game } = a;
  const power = (op: "rest" | "reboot" | "off", title: string, body: string, go: string, sent: string): AskTask => ({
    title: tr(title, { name }),
    body: tr(body, { name }),
    go: tr(go),
    danger: op !== "rest",
    sure: op !== "rest",
    run: async () => {
      await powerControl(addr, op);
      return tr(sent);
    },
  });
  /** The game's own page: it has the checks and the last question. */
  const page = (title: string, body: string, go: string, query = ""): AskTask | null =>
    game && {
      title: tr(title, { game: game.name, name }),
      body: tr(body),
      go: tr(go),
      leaves: true,
      run: async () => {
        a.navigate(`/games/${encodeURIComponent(game.id)}${query}`);
        return null;
      },
    };
  switch (kind) {
    case "wake":
      return {
        title: tr("ask_wake", { name }),
        body: tr("ask_wake_body"),
        go: tr("ask_go_wake"),
        run: async () => {
          await rpWake(addr);
          return tr("ask_wake_sent");
        },
      };
    case "rest":
      return power("rest", "ask_rest", "ask_rest_body", "power_action_standby", "power_rest_sent");
    case "restart":
      return power("reboot", "ask_restart", "ask_restart_body", "power_action_reboot", "power_reboot_sent");
    case "shutdown":
      return power("off", "ask_shutdown", "ask_shutdown_body", "power_action_shutdown", "power_off_sent");
    case "install":
      return page("ask_install", "ask_install_body", "library_install", "?install=1");
    case "uninstall":
      return page("ask_uninstall", "ask_uninstall_body", "ask_go_page");
    case "play":
      return page("ask_play", "ask_play_body", "ask_go_page");
    case "close":
      return {
        title: tr("ask_close", { name }),
        body: tr("ask_close_body"),
        go: tr("ask_go_page"),
        leaves: true,
        run: async () => {
          const r = await getRunningApp(addr);
          if (!r.running || !r.titleId) return tr("home_no_game_running");
          a.navigate(`/games/${encodeURIComponent(r.titleId)}`);
          return null;
        },
      };
    case "backup":
      return {
        title: tr("ask_backup", { name }),
        body: tr("ask_backup_body"),
        go: tr("saves_backup"),
        run: async () => {
          await runAutoBackup(addr);
          return tr("ask_backup_started");
        },
      };
    case "pause":
    case "resume": {
      const pause = kind === "pause";
      return {
        title: tr(pause ? "ask_pause" : "ask_resume", { name }),
        go: tr(pause ? "transfer_pause" : "transfer_resume"),
        run: async () => {
          const p = await planOf(addr);
          const items = pause ? p.pauseItems : p.resumeItems;
          const transfers = pause ? p.pauseTransfers : p.resumeTransfers;
          if (!items.length && !transfers.length) return tr("ask_nothing_to_do");
          await Promise.all([...items.map((id) => (pause ? pauseQueueItem(id) : resumeQueueItem(id))), ...transfers.map((id) => (pause ? pauseTransfer(id) : resumeTransfer(id)))]);
          pollActivityNow();
          void useInstallQueue.getState().refresh();
          return tr("ask_done");
        },
      };
    }
    case "helper":
      return {
        title: tr("cmd_send_helper", { name }),
        go: tr("send_helper"),
        // It has questions of its own (one runs already, a game is open), and says how it went.
        leaves: true,
        run: async () => {
          void sendHelperTo(addr, name, { how: "ask bar" }).catch(() => {});
          return null;
        },
      };
    default:
      return null;
  }
}

/** The answer to a question about the PS4 at `addr`, in one line. */
export async function answerTo(kind: AskKind, a: AskAbout, gameName: (titleId: string) => string): Promise<{ title: string; text: string }> {
  const { tr, addr, name } = a;
  switch (kind) {
    case "space": {
      const s = await freeSpace(addr, "/user", { quiet: true });
      return { title: tr("ask_space", { name }), text: tr("free_space", { free: formatBytes(s.free), total: formatBytes(s.total) }) };
    }
    case "temps":
      return { title: tr("ask_temps", { name }), text: tempsText(tr, await getTemps(addr, { quiet: true })) };
    case "running": {
      const r = await getRunningApp(addr, { quiet: true });
      return { title: tr("ask_running", { name }), text: !r.running ? tr("home_no_game_running") : r.titleId ? gameName(r.titleId) : tr("ask_running_unknown") };
    }
    default: {
      const { counts } = await planOf(addr);
      const text = counts.running + counts.waiting + counts.failed === 0 ? tr("ask_progress_none") : tr("ask_progress_counts", { running: counts.running, waiting: counts.waiting, failed: counts.failed });
      return { title: tr("ask_progress", { name }), text };
    }
  }
}
