/**
 * Sending a file or folder from a network source to the PS4: the engine copies it to this
 * computer first (an Activity entry follows that), then it goes on the upload queue like any
 * other upload (Transfers and Activity follow that).
 */
import {
  cancelSourceFetch,
  createTransfer,
  sourceFetchStatus,
  startSourceFetch,
  type SourceFetch,
} from "../api/engine";
import { logAction } from "../lib/appLog";
import { errorWords, followTransfers, setStopper, useActivity } from "./activity";

const POLL_MS = 1000;

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** The copy's name: the last part of its `remote://` path. */
export function remoteName(remote: string): string {
  const last = remote.replace(/\/+$/, "").split("/").pop() ?? remote;
  try {
    return decodeURIComponent(last);
  } catch {
    return last;
  }
}

/** Copies `remote` here, then queues its upload to `dest` on the PS4. Resolves with the upload's
 *  id once it is queued; throws when the copy failed or was stopped. */
export async function sendFromSource(addr: string, remote: string, dest: string): Promise<string> {
  const { start, update, finish } = useActivity.getState();
  const name = remoteName(remote);
  const act = start("source_fetch", name, { addr, detail: remote });
  let fetch: SourceFetch;
  try {
    fetch = await startSourceFetch(remote);
  } catch (e) {
    finish(act, "failed", { error: errorWords(e) });
    throw e;
  }
  setStopper(act, () => void cancelSourceFetch(fetch.id).catch(() => {}));
  logAction(`source: fetch ${name} (${fetch.id})`);
  for (;;) {
    await sleep(POLL_MS);
    try {
      fetch = await sourceFetchStatus(fetch.id);
    } catch {
      continue;
    }
    update(act, { bytes: fetch.bytesDone, totalBytes: fetch.bytesTotal || undefined });
    if (fetch.state !== "running") break;
  }
  if (fetch.state !== "done") {
    finish(act, fetch.state === "cancelled" ? "stopped" : "failed", { error: fetch.error || undefined });
    throw new Error(fetch.error || fetch.state);
  }
  finish(act, "done", { totalBytes: fetch.bytesTotal || undefined });
  try {
    const id = await createTransfer(addr, fetch.localPath, dest);
    followTransfers(start("upload", name, { addr, detail: dest, transfers: [id] }), [id]);
    logAction(`source: ${name} queued for upload to ${dest}`);
    return id;
  } catch (e) {
    finish(start("upload", name, { addr, detail: dest }), "failed", { error: errorWords(e) });
    throw e;
  }
}
