/**
 * The Payloads screen's memory, kept on this computer only: the payload files sent lately (so
 * they can be sent again after each PS4 start in one click) and each PS4's loader port.
 */
import { create } from "zustand";
import { registerSettingReload } from "./liveSettings";
import { safeGetItem, safeSetItem } from "./safeStorage";

export const PAYLOADS_STORAGE_KEY = "ps4upload.payloads.v1";
/** The ELF loader (each payload in its own process): the default. */
export const ELF_LOADER_PORT = 9021;
/** GoldHEN's own loader (one process shared by every payload). */
export const GOLDHEN_PORT = 9090;
/** How many recent payloads are kept. */
export const MAX_RECENT = 12;

export interface RecentPayload {
  path: string;
  /** When it was last sent (ms since the epoch); absent until the first send. */
  lastSent?: number;
  ok?: boolean;
  port?: number;
  bytes?: number;
  /** The failure in the user's words, when the last send failed. */
  error?: string;
}

/** What runs on a PS4 and starts its ELF loader, as the person said it (the app can't tell before
 *  the helper runs). GoldHEN: the app starts it through port 9090 when a helper send finds none;
 *  nexHEN brings its own. */
export type LoaderHost = "goldhen" | "nexhen";

/** How the ELF loader goes to GoldHEN's port 9090: as the ELF it is, or as raw code with start code
 *  in front of it. GoldHEN's loader was made for raw code, and users report one that takes the ELF
 *  and never starts it (engine own_loader.rs). */
export type LoaderForm = "elf" | "raw";

/** The forms to try, in order: the one that opened port 9021 on this PS4 before comes first. */
export function loaderForms(first?: LoaderForm): readonly [LoaderForm, LoaderForm] {
  return first === "raw" ? ["raw", "elf"] : ["elf", "raw"];
}

/** What the person said of a PS4: what runs on it, and its firmware where it doesn't say it
 *  itself. And what the app learned there: the form of the ELF loader that GoldHEN starts. */
export interface LoaderSaid {
  runs?: LoaderHost;
  firmware?: string;
  /** Only "raw" is kept: an ELF is what goes first anyway. */
  form?: LoaderForm;
}

export interface PayloadsStored {
  recent: RecentPayload[];
  /** Loader port per PS4 address: where Payloads sends. */
  ports: Record<string, number>;
  /** The helper's own port per PS4 address, where the person typed another one than the ELF
   *  loader's (Connection). Never GoldHEN's: there every payload shares one process. */
  helperPorts: Record<string, number>;
  /** What was said of each PS4, by address. */
  said: Record<string, LoaderSaid>;
}

export function validPort(n: unknown): n is number {
  return typeof n === "number" && Number.isInteger(n) && n >= 1 && n <= 65535;
}

/** The PS4's own file server (FTP): it takes the connection and drops a payload half-way ("broken
 *  pipe"), so it is never a port to send to. */
export function isFtpPort(n: unknown): boolean {
  return n === 2121 || n === 21;
}

/** A port a payload may go to. One saved before this was asked is dropped: 9021 counts again. */
export function validLoaderPort(n: unknown): n is number {
  return validPort(n) && !isFtpPort(n);
}

/** A port the helper may go to. */
export function validHelperPort(n: unknown): n is number {
  return validLoaderPort(n) && n !== GOLDHEN_PORT;
}

/** Which of the port choices `port` is. */
export function portChoice(port: number): "9021" | "9090" | "custom" {
  return port === ELF_LOADER_PORT ? "9021" : port === GOLDHEN_PORT ? "9090" : "custom";
}

function parseSaid(v: unknown): Record<string, LoaderSaid> {
  const out: Record<string, LoaderSaid> = {};
  for (const [addr, x] of Object.entries(v && typeof v === "object" ? v : {})) {
    const o = (x && typeof x === "object" ? x : {}) as Record<string, unknown>;
    const one: LoaderSaid = {
      ...(o.runs === "goldhen" || o.runs === "nexhen" ? { runs: o.runs } : {}),
      ...(typeof o.firmware === "string" && o.firmware ? { firmware: o.firmware } : {}),
      ...(o.form === "raw" ? { form: "raw" as const } : {}),
    };
    if (one.runs || one.firmware || one.form) out[addr] = one;
  }
  return out;
}

/** The stored state, with anything unreadable left out. */
export function parseStored(raw: string | null): PayloadsStored {
  const empty: PayloadsStored = { recent: [], ports: {}, helperPorts: {}, said: {} };
  if (!raw) return empty;
  try {
    const p = JSON.parse(raw) as Partial<Record<keyof PayloadsStored, unknown>>;
    const recent = Array.isArray(p.recent)
      ? p.recent
          .filter(
            (r): r is RecentPayload =>
              !!r && typeof r === "object" && typeof (r as RecentPayload).path === "string" && !!(r as RecentPayload).path,
          )
          .map((r) => ({
            path: r.path,
            lastSent: typeof r.lastSent === "number" ? r.lastSent : undefined,
            ok: typeof r.ok === "boolean" ? r.ok : undefined,
            port: validPort(r.port) ? r.port : undefined,
            bytes: typeof r.bytes === "number" ? r.bytes : undefined,
            error: typeof r.error === "string" ? r.error : undefined,
          }))
          .slice(0, MAX_RECENT)
      : [];
    const portsOf = (v: unknown, ok: (n: unknown) => n is number): Record<string, number> =>
      Object.fromEntries(Object.entries(v && typeof v === "object" ? v : {}).filter((e): e is [string, number] => ok(e[1])));
    // Before 0.0.36 one port was for both: one the person typed goes on for the helper too.
    return { recent, ports: portsOf(p.ports, validLoaderPort), helperPorts: portsOf(p.helperPorts ?? p.ports, validHelperPort), said: parseSaid(p.said) };
  } catch {
    return empty;
  }
}

/** `entry` first in the list (replacing the same path), at most MAX_RECENT kept. */
export function withRecent(list: RecentPayload[], entry: RecentPayload): RecentPayload[] {
  return [entry, ...list.filter((r) => r.path !== entry.path)].slice(0, MAX_RECENT);
}

/** The payload among files dropped on the window: the first .elf or .bin, or null. */
export function droppedPayload(paths: readonly string[]): string | null {
  return paths.find((p) => /\.(elf|bin)$/i.test(p)) ?? null;
}

/** The file name of a path on this computer (either slash). */
export function fileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

interface PayloadsState extends PayloadsStored {
  /** The loader port for a PS4 (9021 unless one was saved). */
  portFor: (addr: string) => number;
  setPort: (addr: string, port: number) => void;
  /** Where the helper goes: the ELF loader, unless another port was typed for it. */
  helperPortFor: (addr: string) => number;
  setHelperPort: (addr: string, port: number) => void;
  /** What runs on a PS4 (null: not sure), its firmware, or the form of the ELF loader to send first. */
  say: (addr: string, what: { runs?: LoaderHost | null; firmware?: string; form?: LoaderForm }) => void;
  /** A PS4 that answers at a new address keeps its ports. */
  movePorts: (from: string, to: string) => void;
  /** Back to the defaults (the PS4 is taken off the list). */
  forgetPorts: (addr: string) => void;
  /** Puts the file first, with how its last send went. */
  record: (entry: RecentPayload) => void;
  remove: (path: string) => void;
}

function save(s: PayloadsStored) {
  safeSetItem(PAYLOADS_STORAGE_KEY, JSON.stringify({ recent: s.recent, ports: s.ports, helperPorts: s.helperPorts, said: s.said }));
}

function without<T>(ports: Record<string, T>, addr: string): Record<string, T> {
  const { [addr]: _gone, ...rest } = ports;
  return rest;
}

export const usePayloadsStore = create<PayloadsState>((set, get) => ({
  ...parseStored(safeGetItem(PAYLOADS_STORAGE_KEY)),
  portFor: (addr) => get().ports[addr] ?? ELF_LOADER_PORT,
  setPort: (addr, port) => {
    if (!validLoaderPort(port)) return;
    const ports = { ...get().ports, [addr]: port };
    save({ ...get(), ports });
    set({ ports });
  },
  helperPortFor: (addr) => get().helperPorts[addr] ?? ELF_LOADER_PORT,
  setHelperPort: (addr, port) => {
    if (!validHelperPort(port)) return;
    const helperPorts = { ...get().helperPorts, [addr]: port };
    save({ ...get(), helperPorts });
    set({ helperPorts });
  },
  say: (addr, what) => {
    const { runs, firmware, form, ...rest } = { ...get().said[addr], ...what };
    const one: LoaderSaid = { ...rest, ...(runs ? { runs } : {}), ...(firmware ? { firmware } : {}), ...(form === "raw" ? { form } : {}) };
    const said = { ...without(get().said, addr), ...(one.runs || one.firmware || one.form ? { [addr]: one } : {}) };
    save({ ...get(), said });
    set({ said });
  },
  movePorts: (from, to) => {
    const { ports, helperPorts, said } = get();
    const next = {
      ports: ports[from] ? { ...without(ports, from), [to]: ports[from] } : ports,
      helperPorts: helperPorts[from] ? { ...without(helperPorts, from), [to]: helperPorts[from] } : helperPorts,
      said: said[from] ? { ...without(said, from), [to]: said[from] } : said,
    };
    save({ ...get(), ...next });
    set(next);
  },
  forgetPorts: (addr) => {
    const next = { ports: without(get().ports, addr), helperPorts: without(get().helperPorts, addr), said: without(get().said, addr) };
    save({ ...get(), ...next });
    set(next);
  },
  record: (entry) => {
    const recent = withRecent(get().recent, entry);
    save({ ...get(), recent });
    set({ recent });
  },
  remove: (path) => {
    const recent = get().recent.filter((r) => r.path !== path);
    save({ ...get(), recent });
    set({ recent });
  },
}));

// Changed in another browser of the same engine (lib/sharedPrefs).
registerSettingReload([PAYLOADS_STORAGE_KEY], () => usePayloadsStore.setState(parseStored(safeGetItem(PAYLOADS_STORAGE_KEY))));
