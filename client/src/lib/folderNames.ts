import { EngineError, listDir, type FsEntry } from "../api/engine";

const PAGE = 500;

/** Every name in a PS4 folder, however many pages it takes; none when it is not there. */
export async function namesIn(addr: string, dir: string): Promise<Map<string, FsEntry["kind"]>> {
  const names = new Map<string, FsEntry["kind"]>();
  try {
    for (let at = 0; ; ) {
      const page = await listDir(addr, dir, at, PAGE);
      for (const e of page.entries) names.set(e.name, e.kind);
      at += page.entries.length;
      if (!page.more || page.entries.length === 0) return names;
    }
  } catch (e) {
    if (e instanceof EngineError && e.reason === "not_found") return names;
    throw e;
  }
}
