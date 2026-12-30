/**
 * When Send helper finds nothing on port 9021 (the ELF loader): with GoldHEN, the ELF loader can
 * be started by sending it to GoldHEN's own loader on 9090, then the helper goes to 9021. Which of
 * its releases starts depends on the PS4's firmware ({@link elfLoaderFor}); where none does, it is
 * PS4Upload's own build (third_party/elfldr). nexHEN brings its own.
 *
 * A loader port is never probed here: a connect to it counts as a send. What tells that nothing
 * runs there is the failed send itself (the engine's 502 `loader_closed`).
 */
import { EngineError, type PayloadSource } from "../api/engine";
import { ELF_LOADER_PORT, GOLDHEN_PORT, type LoaderForm } from "./payloads";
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
 * 19); v0.4 has these six. PS4Upload's own build knows every firmware of its newest source and
 * loads no web libraries; it goes only where no release starts, so nothing that works today
 * changes. FAQ.md has the same table.
 */
export const LOADER_TABLE = {
  old: { firmwares: [505, 550, 555, 556, 600, 620], tag: "v0.4" },
  newest: { from: 650, to: 1350, atLeast: "v0.7" },
  own: { firmwares: [400, 401, 405, 406, 407, 450, 455, 470, 471, 472, 473, 474, 500, 501, 503, 507, 553, 602, 1352, 1400, 1402, 1404] },
} as const;

/** Which ELF loader to send to a PS4. `newest`: the newest release, if it is no older than
 *  `atLeast`. `own`: PS4Upload's own build. `none`: none is known to start there. `ask`: its
 *  firmware is not known. */
export type LoaderChoice =
  | { kind: "tag"; tag: string }
  | { kind: "newest"; atLeast: string }
  | { kind: "own" }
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
  const own: LoaderChoice = (LOADER_TABLE.own.firmwares as readonly number[]).includes(fw) ? { kind: "own" } : { kind: "none" };
  if ((old.firmwares as readonly number[]).includes(fw)) return { kind: "tag", tag: old.tag };
  if (fw < newest.from) return own;
  if (fw <= newest.to) return { kind: "newest", atLeast: newest.atLeast };
  // Newer than what v0.7 knows: a release after it may.
  return latest && (compareVersions(latest, newest.atLeast) ?? 0) > 0 ? { kind: "tag", tag: latest } : own;
}

/** Whether a newer release than the table's could change the answer for this firmware. */
export function mayNeedNewer(firmware: string | null | undefined): boolean {
  return (firmwareNumber(firmware) ?? 0) > LOADER_TABLE.newest.to;
}

/** The firmwares to choose from when the PS4's is not known, each with one that stands for it. */
export const FIRMWARE_CHOICES: readonly { label: string; firmware: string }[] = [
  { label: "4.00 – 5.03, 5.07, 5.53, 6.02", firmware: "5.03" },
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
  /** PS4Upload's own build of the loader: its file on the engine's computer. */
  own: () => Promise<string>;
  /** Sends a file on the engine's computer to the PS4's loader on `port`; `raw`: as raw code. */
  send: (addr: string, path: string, port: number, raw: boolean) => Promise<unknown>;
  wait: (ms: number) => Promise<void>;
}

export type LoaderStep = "download" | "send" | "send_raw" | "wait";

function fits(tag: string, choice: LoaderChoice): boolean {
  if (choice.kind === "tag") return tag === choice.tag;
  return choice.kind === "newest" && (compareVersions(tag, choice.atLeast) ?? -1) >= 0;
}

/** The ELF loader's file for `choice`: a copy of that release downloaded before when there is one,
 *  else that release. Another one is never given. */
export async function elfLoaderFile(
  choice: LoaderChoice,
  deps: Pick<LoaderStartDeps, "sources" | "download" | "own">,
  onStep?: (s: LoaderStep) => void,
): Promise<string> {
  if (choice.kind === "own") return deps.own();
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

/** Starts the ELF loader through GoldHEN: its file to port 9090, as an ELF or as raw code (`form`),
 *  then a few seconds for the PS4 to start it. Throws as the download or the send does. */
export async function startElfLoader(
  addr: string,
  choice: LoaderChoice,
  deps: LoaderStartDeps,
  onStep?: (s: LoaderStep) => void,
  form: LoaderForm = "elf",
): Promise<void> {
  const path = await elfLoaderFile(choice, deps, onStep);
  onStep?.(form === "raw" ? "send_raw" : "send");
  await deps.send(addr, path, GOLDHEN_PORT, form === "raw");
  onStep?.("wait");
  await deps.wait(LOADER_START_WAIT_MS);
}
