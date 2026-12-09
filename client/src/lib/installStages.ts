/**
 * An install row's steps on one line: (Remove old copy ›) Sending › Installing › Done. The PS4
 * downloads the package from this computer (sending), then puts it in place (installing). Pure,
 * so the rules are tested without a PS4.
 */
import type { InstallItem } from "./install";

export type InstallStageKey = "uninstall" | "send" | "install" | "done";
export type InstallStageState = "waiting" | "active" | "done" | "failed";

export interface InstallStage {
  key: InstallStageKey;
  state: InstallStageState;
}

type StageItem = Pick<InstallItem, "state" | "reinstall" | "transferred" | "length" | "problem">;

/** The steps of a row, or none for a row that has nothing to show on a rail ("already installed"). */
export function installStages(item: StageItem): InstallStage[] {
  if (item.state === "already") return [];
  const keys: InstallStageKey[] = [];
  if (item.reinstall) keys.push("uninstall");
  keys.push("send", "install", "done");

  const sent = item.length > 0 && item.transferred >= item.length;
  let current: InstallStageKey;
  switch (item.state) {
    case "waiting":
      return keys.map((key) => ({ key, state: "waiting" }));
    case "done":
      return keys.map((key) => ({ key, state: "done" }));
    case "uninstalling":
      current = "uninstall";
      break;
    case "starting":
      current = "send";
      break;
    default:
      // installing or failed: past the download once every byte reached the PS4.
      current =
        item.state === "failed" && item.reinstall && item.problem?.key === "install_err_uninstall"
          ? "uninstall"
          : sent
            ? "install"
            : "send";
  }
  const at = keys.indexOf(current);
  const failed = item.state === "failed";
  return keys.map((key, i): InstallStage => ({
    key,
    state: i < at ? "done" : i === at ? (failed ? "failed" : "active") : "waiting",
  }));
}
