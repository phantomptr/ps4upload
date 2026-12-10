/**
 * Sending a file or folder from a network source to the PS4: the engine reads it from the server
 * and sends it on as it comes, as an upload like any other (Transfers and Activity follow it).
 */
import { createTransfer } from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorWords, followTransfers, useActivity } from "./activity";

/** The name of what a `remote://` path leads to: its last part. */
export function remoteName(remote: string): string {
  const last = remote.replace(/\/+$/, "").split("/").pop() ?? remote;
  try {
    return decodeURIComponent(last);
  } catch {
    return last;
  }
}

/** Queues `remote`'s upload to `dest` on the PS4. Resolves with the upload's id; throws when it
 *  could not be queued (the server does not answer, the file is gone). */
export async function sendFromSource(addr: string, remote: string, dest: string): Promise<string> {
  const { start, finish } = useActivity.getState();
  const name = remoteName(remote);
  const act = start("upload", name, { addr, detail: dest });
  try {
    const id = await createTransfer(addr, remote, dest);
    followTransfers(act, [id]);
    logAction(`source: ${name} queued for upload to ${dest}`);
    return id;
  } catch (e) {
    finish(act, "failed", { error: errorWords(e) });
    throw e;
  }
}
