// What Payloads › Library shows, from the engine's catalog, sources and last update check. Pure
// (library.test.ts).
import type { CatalogPayload, PayloadSource, PayloadUpdate, PayloadVersion } from "../../api/engine";

/** One payload: a catalog entry (with its download, once there is one) or a source the user added. */
export interface LibraryItem {
  id: string;
  name: string;
  /** The engine's English line; "" for a source the user added. */
  role: string;
  homepage: string;
  /** Where its releases are, to download one in a web browser. */
  releasesUrl: string;
  /** Its own project added by the user, not one of the catalog's. */
  custom: boolean;
  /** False for one set up from its project's page: nothing here can download it. */
  downloadable: boolean;
  current: PayloadVersion | null;
  versions: PayloadVersion[];
}

/** The catalog's payloads and the user's own sources. */
export function libraryItems(catalog: readonly CatalogPayload[], sources: readonly PayloadSource[]): LibraryItem[] {
  const ids = new Set(catalog.map((c) => c.id));
  return [
    ...catalog.map((c) => {
      const s = sources.find((x) => x.id === c.id);
      return {
        id: c.id,
        name: c.name,
        role: c.role,
        homepage: c.homepage,
        releasesUrl: c.releasesUrl,
        custom: false,
        downloadable: !!c.assetHint,
        current: s?.current ?? null,
        versions: s?.versions ?? [],
      };
    }),
    ...sources
      .filter((s) => !ids.has(s.id))
      .map((s) => ({
        id: s.id,
        name: s.name,
        role: "",
        homepage: s.releasesUrl,
        releasesUrl: s.releasesUrl,
        custom: true,
        downloadable: true,
        current: s.current,
        versions: s.versions,
      })),
  ];
}

/** The release the last check found newer than the copies here, or null. */
export function newerVersion(item: LibraryItem, update: PayloadUpdate | undefined): string | null {
  if (!item.current || !update?.newer || !update.latest) return null;
  return item.versions.some((v) => v.tag === update.latest) ? null : update.latest;
}

/** The kept copies not in use: downloaded before the one in use, and after it. */
export function keptCopies(item: LibraryItem): { older: PayloadVersion[]; newer: PayloadVersion[] } {
  const at = item.versions.findIndex((v) => v.tag === item.current?.tag);
  if (at < 0) return { older: [], newer: [] };
  return { older: item.versions.slice(at + 1), newer: item.versions.slice(0, at) };
}

/** `items` whose name, text or project holds `query`. */
export function matching(items: readonly LibraryItem[], query: string, textOf: (i: LibraryItem) => string): LibraryItem[] {
  const q = query.trim().toLowerCase();
  if (!q) return [...items];
  return items.filter((i) => [i.name, i.role, textOf(i), i.homepage].join(" ").toLowerCase().includes(q));
}

export type LibraryGroupId = "enablers" | "loader" | "net" | "dev" | "other";

// By what a payload is for. One this build does not know (a newer engine's) goes last.
const GROUPS: ReadonlyArray<{ id: LibraryGroupId; ids: readonly string[] }> = [
  { id: "enablers", ids: ["goldhen", "nexhen"] },
  { id: "loader", ids: ["elfldr"] },
  { id: "net", ids: ["ftpsrv", "nanodns", "np-fake-signin"] },
  { id: "dev", ids: ["klogsrv"] },
];

/** `items` as groups, empty ones left out. */
export function groupItems<P extends { id: string }>(items: readonly P[]): Array<{ id: LibraryGroupId; items: P[] }> {
  const known = new Set(GROUPS.flatMap((g) => g.ids));
  return [
    ...GROUPS.map((g) => ({
      id: g.id,
      items: g.ids.flatMap((id) => items.filter((p) => p.id === id)),
    })),
    { id: "other" as const, items: items.filter((p) => !known.has(p.id)) },
  ].filter((g) => g.items.length > 0);
}
