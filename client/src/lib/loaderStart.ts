/**
 * When Send helper finds nothing on port 9021 (the ELF loader): with GoldHEN, the ELF loader can
 * be started by sending it to GoldHEN's own loader on 9090, then the helper goes to 9021. Which of
 * its releases starts depends on the PS4's firmware ({@link elfLoaderFor}); nexHEN brings its own.
 *
 * A loader port is never probed here: a connect to it counts as a send. What tells that nothing
 * runs there is the failed send itself (the engine's 502 `loader_closed`).
 */
import { EngineError, type PayloadSource } from "../api/engine";
import { ELF_LOADER_PORT, GOLDHEN_PORT } from "./payloads";
import { compareVersions } from "./version";

/** The payload catalog's ELF loader (engine payload_catalog.rs). */
export const ELF_LOADER_ID = "elfldr";

/** How long the PS4 gets to start the ELF loader before the helper is sent to it. */
export const LOADER_START_WAIT_MS = 5000;

/**
 * Which release of the ELF loader starts on which firmware (firmware 9.00 is 900 here).
 *
 * The kernel offsets a release knows are in its bootstrap-elf.c (github.com/ps4-payload-dev/elfldr):
 * v0.7 has 13.50 as the newest. Below 6.50, v0.5 and newer are reported not to start (its issue
 * 19); v0.4 has these six. FAQ.md has the same table.
 */
const LOADER_TABLE = {
  old: { firmwares: [505, 550, 555, 556, 600, 620], tag: "v0.4" },
  newest: { from: 650, to: 1350, atLeast: "v0.7" },
} as const;

/** Which ELF loader to send to a PS4. `newest`: the newest release, if it is no older than
 *  `atLeast`. `none`: no release is known to start there. `ask`: its firmware is not known. */
export type LoaderChoice =
  | { kind: "tag"; tag: string }
  | { kind: "newest"; atLeast: string }
  | { kind: "none" }
  | { kind: "ask" };

/** A firmware as one number: "9.00", "09008031" (discovery) and "9.000.001" are 900, "13.520.011"
 *  is 1352. Null when it is none. */
export function firmwareNumber(text: string | null | undefined): number | null {
  const t = (text ?? "").trim();
  const m = /^(\d{1,2})\.(\d{1,3})(?:\.\d+)?$/.exec(t) ?? /^(\d\d)(\d\d)\d{4}$/.exec(t);
  return m ? Number(m[1]) * 100 + Number(m[2].slice(0, 2).padEnd(2, "0")) : null;
}

/** The ELF loader for a firmware. `latest`: the newest release's tag, where it was looked up. */
export function elfLoaderFor(firmware: string | null | undefined, latest?: string | null): LoaderChoice {
  const fw = firmwareNumber(firmware);
  if (fw === null) return { kind: "ask" };
  const { old, newest } = LOADER_TABLE;
  if ((old.firmwares as readonly number[]).includes(fw)) return { kind: "tag", tag: old.tag };
  if (fw < newest.from) return { kind: "none" };
  if (fw <= newest.to) return { kind: "newest", atLeast: newest.atLeast };
  // Newer than what v0.7 knows: a release after it may.
  return latest && (compareVersions(latest, newest.atLeast) ?? 0) > 0 ? { kind: "tag", tag: latest } : { kind: "none" };
}

/** Whether a newer release than the table's could change the answer for this firmware. */
export function mayNeedNewer(firmware: string | null | undefined): boolean {
  return (firmwareNumber(firmware) ?? 0) > LOADER_TABLE.newest.to;
}

/** The firmwares to choose from when the PS4's is not known, each with one that stands for it. */
export const FIRMWARE_CHOICES: readonly { label: string; firmware: string }[] = [
  { label: "5.05, 5.50, 5.55, 5.56, 6.00, 6.20", firmware: "5.05" },
  { label: "6.50 – 13.50", firmware: "6.50" },
  { label: "13.52 – 14.04", firmware: "13.52" },
];

/** The engine said nothing took the connection on the loader's port: nothing was sent. */
export function isLoaderClosed(e: unknown): boolean {
  return e instanceof EngineError && e.reason === "loader_closed";
}

/** Whether a failed helper send to `port` should show how to start the ELF loader. */
export function showLoaderHelp(e: unknown, port: number): boolean {
  return port === ELF_LOADER_PORT && isLoaderClosed(e);
}

export interface LoaderStartDeps {
  /** The payload sources (Payloads), to find an ELF loader downloaded before. */
  sources: () => Promise<PayloadSource[]>;
  /** Downloads a release of a catalog entry: `tag`'s, else the newest. */
  download: (id: string, tag?: string) => Promise<PayloadSource>;
  /** Sends a file on the engine's computer to the PS4's loader on `port`. */
  send: (addr: string, path: string, port: number) => Promise<unknown>;
  wait: (ms: number) => Promise<void>;
}

export type LoaderStep = "download" | "send" | "wait";

function fits(tag: string, choice: LoaderChoice): boolean {
  if (choice.kind === "tag") return tag === choice.tag;
  return choice.kind === "newest" && (compareVersions(tag, choice.atLeast) ?? -1) >= 0;
}

/** The ELF loader's file for `choice`: a copy of that release downloaded before when there is one,
 *  else that release. Another one is never given. */
export async function elfLoaderFile(
  choice: LoaderChoice,
  deps: Pick<LoaderStartDeps, "sources" | "download">,
  onStep?: (s: LoaderStep) => void,
): Promise<string> {
  const kept = await deps.sources().then(
    (list) => {
      const s = list.find((x) => x.id === ELF_LOADER_ID);
      return [s?.current, ...(s?.versions ?? [])].find((v) => v?.path && fits(v.tag, choice))?.path;
    },
    () => undefined,
  );
  if (kept) return kept;
  onStep?.("download");
  const got = (await deps.download(ELF_LOADER_ID, choice.kind === "tag" ? choice.tag : undefined)).current;
  if (!got?.path) throw new EngineError("bad_response", "the ELF loader's download has no file");
  if (!fits(got.tag, choice)) throw new EngineError("bad_response", `the ELF loader's download is ${got.tag}`);
  return got.path;
}

/** Starts the ELF loader through GoldHEN: its file to port 9090, then a few seconds for the PS4 to
 *  start it. Throws as the download or the send does. */
export async function startElfLoader(
  addr: string,
  choice: LoaderChoice,
  deps: LoaderStartDeps,
  onStep?: (s: LoaderStep) => void,
): Promise<void> {
  const path = await elfLoaderFile(choice, deps, onStep);
  onStep?.("send");
  await deps.send(addr, path, GOLDHEN_PORT);
  onStep?.("wait");
  await deps.wait(LOADER_START_WAIT_MS);
}
