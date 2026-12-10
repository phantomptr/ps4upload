/** Copying to another PS4 (components/CopyToPs4.tsx): the picked items' checks taken together. */
import type { CopyToCheck } from "../api/engine";

export interface CopySummary {
  files: number;
  bytes: number;
  links: number;
  /** The least free space any of the checks saw. */
  free: number;
  /** All of them fit together. */
  fits: boolean;
  /** Where something is already, on the other PS4. */
  existing: string[];
  /** One of those can't be copied over (a file where a folder is, or the other way round). */
  blocked: boolean;
}

export function copySummary(checks: readonly CopyToCheck[]): CopySummary {
  let files = 0;
  let bytes = 0;
  let links = 0;
  // A folder that is there already takes only what is new: the PS4 checks that as it goes.
  let needed = 0;
  for (const c of checks) {
    files += c.files;
    bytes += c.bytes;
    links += c.links;
    if (!(c.folder && c.exists)) needed += c.bytes;
  }
  const free = checks.length > 0 ? Math.min(...checks.map((c) => c.freeBytes)) : 0;
  const there = checks.filter((c) => c.exists);
  return {
    files,
    bytes,
    links,
    free,
    fits: needed <= free && checks.every((c) => c.fits),
    existing: there.map((c) => c.target),
    blocked: there.some((c) => !c.replaceable),
  };
}
