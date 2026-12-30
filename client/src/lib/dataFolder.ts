// Whether the engine can keep anything (`GET /api/data-folder`). On a NAS the folder it keeps its
// pairing key in often belongs to another user: every pairing then failed with a bare I/O error.

import { getDataFolder } from "../api/engine";

export interface DataFolderProblem {
  dir: string;
  /** uid:gid of the folder. */
  owner?: string | null;
  /** uid:gid the engine runs as. */
  user?: string | null;
  error: string;
  /** In Docker: the command that repairs it. */
  command?: string | null;
  /** The folder can be written again; the engine still needs a restart. */
  restart: boolean;
  /** It is mounted read-only: no change of owner helps. */
  read_only?: boolean;
}

/** null: nothing wrong, or an engine without the route. Throws when the engine can't be asked. */
export function fetchDataFolderProblem(): Promise<DataFolderProblem | null> {
  return getDataFolder({ quiet: true, timeoutMs: 10_000 });
}

type Tr = (key: string, vars: Record<string, string | number> | undefined, fallback: string) => string;

/** The problem in words: what fails, whose folder it is, and what to do. */
export function dataFolderText(p: DataFolderProblem, tr: Tr): { title: string; body: string; todo: string } {
  return {
    title: tr(
      "data_folder_title",
      undefined,
      "PS4Upload can't write to its data folder, so it can't pair with a PS4 or save anything.",
    ),
    body: p.restart
      ? ""
      : p.read_only
        ? tr("data_folder_readonly", { dir: p.dir }, "The folder {dir} is mounted read-only.")
        : tr(
            "data_folder_body",
            { dir: p.dir, owner: p.owner || "?", user: p.user || "?" },
            "The folder {dir} belongs to user {owner}, but PS4Upload runs as {user}.",
          ),
    todo: p.restart
      ? tr("data_folder_restart", undefined, "The folder can be written now. Restart PS4Upload.")
      : p.read_only
        ? tr(
            "data_folder_readonly_todo",
            undefined,
            'Mount it so that it can be written (in Docker: a volume there without ":ro"), then restart PS4Upload.',
          )
        : p.command
          ? tr(
              "data_folder_docker",
              undefined,
              "Run this on the server (ps4upload is the container's name), then restart the container:",
            )
          : tr("data_folder_other", undefined, "Give this user write access to the folder, then restart PS4Upload."),
  };
}
