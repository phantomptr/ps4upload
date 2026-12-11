/** What PS4Upload keeps in its own folder on the PS4 (Volumes): the snapshots, and the files its
 *  tests leave. Its logs, keys and backups of settings are not listed: they are small, and the
 *  helper needs them. */
import { listDir } from "../api/engine";

export interface KeptRow {
  kind: "snapshots" | "tests";
  path: string;
  bytes: number;
}

const ROOT = "/data/ps4upload";
const KNOWN: Readonly<Record<string, KeptRow["kind"]>> = { backups: "snapshots", speedtest: "tests", "avatar-stage": "tests" };
/** Deeper than a snapshot's files are (name, time, file). */
const DEPTH = 3;
const PAGE = 200;

type Lister = typeof listDir;

async function sizeOf(list: Lister, addr: string, path: string, depth: number): Promise<number> {
  let bytes = 0;
  for (let at = 0; ; ) {
    const page = await list(addr, path, at, PAGE, { quiet: true });
    for (const e of page.entries) {
      if (e.kind === "file") bytes += e.size;
      else if (e.kind === "dir" && depth > 0) bytes += await sizeOf(list, addr, `${path}/${e.name}`, depth - 1);
    }
    at += page.entries.length;
    if (!page.more || page.entries.length === 0) return bytes;
  }
}

export async function keptByApp(addr: string, list: Lister = listDir): Promise<KeptRow[]> {
  const out: KeptRow[] = [];
  for (const e of (await list(addr, ROOT, 0, PAGE, { quiet: true })).entries) {
    if (!(e.name in KNOWN) || e.kind === "link") continue;
    const path = `${ROOT}/${e.name}`;
    const bytes = e.kind === "file" ? e.size : await sizeOf(list, addr, path, DEPTH);
    if (bytes > 0) out.push({ kind: KNOWN[e.name], path, bytes });
  }
  return out.sort((a, b) => b.bytes - a.bytes);
}
