// The places games come from, as people name them ("my Synology", "the Windows PC"), and what each
// one may speak. A person picks the place; which protocol answers there is for Connect to find out
// (lib/placeConnect.ts).

import type { CloudProtocol, ServerProtocol } from "../api/engine";

export type PlaceGroup = "nas" | "computers" | "cloud" | "other";

export type PlaceId =
  | "synology"
  | "qnap"
  | "ugreen"
  | "truenas"
  | "unraid"
  | "asustor"
  | "fnos"
  | "zspace"
  | "nas"
  | "windows"
  | "mac"
  | "linux"
  | "phone"
  | "nextcloud"
  | "openlist"
  | "server"
  | CloudProtocol;

/** One way in: a protocol, the one port it is looked for on, and the folder it starts in. */
export interface Way {
  protocol: ServerProtocol;
  port: number;
  startPath?: string;
}

export interface Place {
  id: PlaceId;
  group: PlaceGroup;
  /** What it may speak, the likeliest first and last the one, if any, that is not encrypted. None: a
   *  cloud drive. */
  ways: readonly Way[];
  /** Where its own settings turn file sharing on, as its menus are named in English. */
  menu?: string;
}

const SMB: Way = { protocol: "smb", port: 445 };
const SFTP: Way = { protocol: "sftp", port: 22 };
const FTPS: Way = { protocol: "ftps", port: 21 };
const FTP: Way = { protocol: "ftp", port: 21 };
const NAS: readonly Way[] = [SMB, SFTP, FTPS, FTP];

export const PLACES: readonly Place[] = [
  {
    id: "synology",
    group: "nas",
    ways: [SMB, SFTP, { protocol: "webdavs", port: 5006 }, FTPS, FTP],
    menu: "Control Panel › File Services › SMB",
  },
  { id: "qnap", group: "nas", ways: NAS, menu: "Control Panel › Network & File Services › Win/Mac/NFS/WebDAV" },
  { id: "ugreen", group: "nas", ways: NAS },
  { id: "truenas", group: "nas", ways: NAS, menu: "Shares › Windows (SMB) Shares" },
  { id: "unraid", group: "nas", ways: NAS, menu: "Settings › SMB" },
  { id: "asustor", group: "nas", ways: NAS },
  { id: "fnos", group: "nas", ways: NAS },
  { id: "zspace", group: "nas", ways: NAS },
  { id: "nas", group: "nas", ways: NAS },
  { id: "windows", group: "computers", ways: [SMB] },
  { id: "mac", group: "computers", ways: [SMB, SFTP] },
  { id: "linux", group: "computers", ways: [SFTP, SMB] },
  // Without an address that says it: the ports the usual apps start with.
  {
    id: "phone",
    group: "computers",
    ways: [{ protocol: "sftp", port: 2222 }, { protocol: "ftps", port: 2121 }, { protocol: "ftp", port: 2121 }],
  },
  { id: "gdrive", group: "cloud", ways: [] },
  { id: "onedrive", group: "cloud", ways: [] },
  { id: "baidu", group: "cloud", ways: [] },
  { id: "dropbox", group: "cloud", ways: [] },
  {
    id: "nextcloud",
    group: "other",
    ways: [{ protocol: "webdavs", port: 443 }, { protocol: "webdav", port: 80 }],
  },
  // They listen on 5244 and serve WebDAV under /dav.
  {
    id: "openlist",
    group: "other",
    ways: [{ protocol: "webdavs", port: 5244, startPath: "/dav" }, { protocol: "webdav", port: 5244, startPath: "/dav" }],
  },
  { id: "server", group: "other", ways: [SFTP, FTPS, { protocol: "webdavs", port: 443 }, SMB, FTP] },
];

export function placeById(id: PlaceId): Place {
  return PLACES.find((p) => p.id === id) ?? PLACES[PLACES.length - 1];
}

type Tr = (key: string) => string;

/** What the place is called. Product names are the same in every language. */
export function placeName(id: PlaceId, tr: Tr): string {
  switch (id) {
    case "synology":
      return "Synology";
    case "qnap":
      return "QNAP";
    case "ugreen":
      return "UGREEN";
    case "truenas":
      return "TrueNAS";
    case "unraid":
      return "Unraid";
    case "asustor":
      return "ASUSTOR";
    case "fnos":
      return "fnOS (飞牛)";
    case "zspace":
      return "ZSpace (极空间)";
    case "nas":
      return tr("place_other_nas");
    case "windows":
      return tr("place_windows");
    case "mac":
      return "Mac";
    case "linux":
      return tr("place_linux");
    case "phone":
      return tr("place_phone");
    case "gdrive":
      return "Google Drive";
    case "onedrive":
      return "OneDrive";
    case "dropbox":
      return "Dropbox";
    case "baidu":
      return tr("place_baidu");
    case "nextcloud":
      return "Nextcloud";
    case "openlist":
      return "OpenList / AList";
    case "server":
      return tr("place_other_server");
  }
}

/** A protocol as its own name, for "Trying SFTP…". */
export function protocolName(p: ServerProtocol): string {
  return { smb: "SMB", ftp: "FTP", ftps: "FTPS", sftp: "SFTP", webdav: "WebDAV (HTTP)", webdavs: "WebDAV (HTTPS)", nfs: "NFS" }[p];
}

/** A password goes over the network as it is. */
export function isClear(p: ServerProtocol): boolean {
  return p === "ftp" || p === "webdav";
}

/** What was typed or pasted as an address, in its parts. */
export interface Address {
  /** Lower case, "" for none. `\\nas\share` reads as smb. */
  scheme: string;
  host: string;
  port?: number;
  /** With a slash in front, "" for none. */
  path: string;
  /** A sign-in that stood in front of the server. */
  user: string;
  password: string;
  /** The address without that sign-in: the only form of it that may stay on show. */
  plain: string;
}

function decoded(s: string): string {
  try {
    return decodeURIComponent(s);
  } catch {
    return s;
  }
}

/** Where the `@` after a user and password is, or -1. As the engine reads it (typed_host.rs). */
function signInEnd(rest: string): number {
  const first = rest.split(/[/\\]/)[0];
  const at = first.lastIndexOf("@");
  if (at >= 0) return at;
  const colon = first.indexOf(":");
  const isServer = first.startsWith("[") || first.split(":").length > 2 || colon < 0 || /^\d*$/.test(first.slice(colon + 1));
  // A password with a slash in it.
  if (!isServer) return rest.indexOf("@");
  // `DOMAIN\user:password@nas`: no folder's name holds a colon.
  const line = rest.split("/")[0];
  const [end, backslash] = [line.lastIndexOf("@"), line.indexOf("\\")];
  return backslash >= 0 && backslash < end && line.slice(backslash, end).includes(":") ? end : -1;
}

export function readAddress(raw: string): Address {
  const typed = raw.trim();
  const schemed = /^([a-z][a-z0-9+.-]*):\/\//i.exec(typed);
  let scheme = schemed ? schemed[1].toLowerCase() : "";
  let rest = typed.slice(schemed?.[0].length ?? 0);
  if (!scheme && /^(\\\\|\/\/)/.test(rest)) scheme = "smb";
  rest = rest.replace(/^[\\/]+/, "");
  let user = "";
  let password = "";
  const at = signInEnd(rest);
  if (at >= 0) {
    const before = rest.slice(0, at);
    const colon = before.indexOf(":");
    const plain = (s: string) => (schemed ? decoded(s) : s);
    user = plain(colon < 0 ? before : before.slice(0, colon));
    password = colon < 0 ? "" : plain(before.slice(colon + 1));
    rest = rest.slice(at + 1);
  }
  const front = schemed ? schemed[0] : scheme === "smb" ? "\\\\" : "";
  const plain = `${front}${rest}`;
  const cut = rest.search(/[/\\?#]/);
  const authority = cut < 0 ? rest : rest.slice(0, cut);
  const path = cut < 0 ? "" : rest.slice(cut).split(/[?#]/)[0].replace(/\\/g, "/").replace(/\/+/g, "/").replace(/\/$/, "");
  const parts = /^(\[[^\]]+\]|[^:]*)(?::(\d{1,5}))?$/.exec(authority);
  const port = Number(parts?.[2]);
  return {
    scheme,
    // More than one colon without brackets: an IPv6 address on its own.
    host: (parts ? parts[1] : authority).replace(/^\[|\]$/g, "").trim(),
    port: port > 0 && port < 65536 ? port : undefined,
    path: schemed ? decoded(path) : path,
    user,
    password,
    plain,
  };
}

/** Ports of the pages a NAS is set up on, which people paste from their browser. */
const NAS_PAGES = new Set([80, 443, 5000, 5001, 8080, 8443, 9443]);

const BY_PORT: Readonly<Record<number, readonly ServerProtocol[]>> = {
  21: ["ftps", "ftp"],
  22: ["sftp"],
  80: ["webdav"],
  443: ["webdavs"],
  445: ["smb"],
  2121: ["ftps", "ftp"],
  2222: ["sftp"],
  5005: ["webdav"],
  5006: ["webdavs"],
};

const BY_SCHEME: Readonly<Record<string, readonly ServerProtocol[]>> = {
  smb: ["smb"],
  cifs: ["smb"],
  sftp: ["sftp"],
  ssh: ["sftp"],
  // The same server, asked for encryption first.
  ftp: ["ftps", "ftp"],
  ftps: ["ftps"],
  http: ["webdav"],
  dav: ["webdav"],
  https: ["webdavs"],
  davs: ["webdavs"],
};

const DEFAULT_PORT: Readonly<Record<ServerProtocol, number>> = {
  smb: 445,
  ftp: 21,
  ftps: 21,
  sftp: 22,
  webdav: 80,
  webdavs: 443,
  nfs: 2049,
};

/** The ways to try at the typed address, in order: one port each, and nothing the address rules out. */
export function waysTo(place: Place, a: Address): Way[] {
  const web = ["http", "https", "dav", "davs"].includes(a.scheme);
  const served = (p: ServerProtocol) => place.ways.find((w) => w.protocol === p);
  const here = place.group === "nas" || place.group === "computers";
  // The address of a NAS's own page says which machine it is, and nothing about its files.
  const page = here && (web || (!a.scheme && a.port !== undefined && NAS_PAGES.has(a.port)));
  const port = page && (a.port === undefined || NAS_PAGES.has(a.port)) ? undefined : a.port;
  if (page && port === undefined) return [...place.ways];
  const known = (!page && BY_SCHEME[a.scheme]) || (port !== undefined && BY_PORT[port]) || null;
  if (known)
    return known.map((protocol) => ({
      protocol,
      port: port ?? served(protocol)?.port ?? DEFAULT_PORT[protocol],
      startPath: served(protocol)?.startPath,
    }));
  if (port === undefined) return [...place.ways];
  // Another port: a file server somebody moved. SMB is not moved in practice.
  const movable = place.ways.filter((w) => w.protocol !== "smb");
  return (movable.length > 0 ? movable : place.ways).map((w) => ({ ...w, port }));
}

/** The folder on the server a way starts in. */
export function startFolder(place: Place, way: Way, a: Address, user: string): string {
  if (place.id === "nextcloud") {
    if (a.path.includes("/remote.php/")) return a.path;
    // The address of its web page: its files are under remote.php, under the user's own name.
    const base = a.path.replace(/\/(index\.php|apps|login)(\/.*)?$/, "");
    return `${base}/remote.php/dav/files/${user}`;
  }
  // The path of a NAS's own page is no folder.
  const web = a.scheme === "http" || a.scheme === "https";
  if (web && way.protocol !== "webdav" && way.protocol !== "webdavs") return "";
  if (place.id === "openlist" && !a.path.startsWith("/dav")) return "/dav";
  return a.path || (way.startPath ?? "");
}
