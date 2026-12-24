/** What the ELF loader's choice needs to know of a PS4 (lib/loaderStart): its firmware, and what
 *  was said of it (lib/payloads) where it doesn't say it itself. */
import { useEffect, useState } from "react";
import { payloadReleases } from "../api/engine";
import { ELF_LOADER_ID, elfLoaderFor, mayNeedNewer, type LoaderChoice } from "../lib/loaderStart";
import { usePayloadsStore } from "../lib/payloads";
import { useConsoleRuntime, useConsoleStatusStore } from "./consoleStatus";
import { scanForConsoles, useDiscoverStore } from "./discover";

/** A PS4's firmware: what its helper says, else what it says of itself when it is looked for on the
 *  network. */
export function usePs4Firmware(addr: string): string | undefined {
  const status = useConsoleRuntime(addr).status?.firmware;
  const found = useDiscoverStore((s) => s.found?.find((f) => f.addr === addr)?.firmware);
  return status ?? found;
}

/** The ELF loader for the PS4 at `addr`, or for `picked` while its own firmware is not known.
 *  Looks for the PS4 when that is so, and for a newer release where only one could do. */
export function useLoaderChoice(addr: string, picked?: string | null): { known: boolean; choice: LoaderChoice } {
  const own = usePs4Firmware(addr);
  const said = usePayloadsStore((s) => s.said[addr]?.firmware);
  const firmware = own ?? picked ?? said;
  const [latest, setLatest] = useState<string | null>(null);
  const unknown = own === undefined;
  useEffect(() => {
    if (unknown) void scanForConsoles();
  }, [addr, unknown]);
  const newer = mayNeedNewer(firmware);
  useEffect(() => {
    if (!newer) return;
    let gone = false;
    payloadReleases(ELF_LOADER_ID, { quiet: true }).then(
      (list) => !gone && setLatest(list.find((r) => !r.prerelease)?.tag ?? null),
      () => undefined,
    );
    return () => {
      gone = true;
    };
  }, [newer]);
  return { known: !unknown, choice: elfLoaderFor(firmware, latest) };
}

/** The same answer, once, for a send that needs it now. */
export async function loaderChoiceNow(addr: string): Promise<LoaderChoice> {
  const own = () =>
    useConsoleStatusStore.getState().byAddr[addr]?.status?.firmware ??
    useDiscoverStore.getState().found?.find((f) => f.addr === addr)?.firmware;
  if (!own()) await scanForConsoles();
  const firmware = own() ?? usePayloadsStore.getState().said[addr]?.firmware;
  const latest = mayNeedNewer(firmware)
    ? await payloadReleases(ELF_LOADER_ID, { quiet: true }).then(
        (list) => list.find((r) => !r.prerelease)?.tag ?? null,
        () => null,
      )
    : null;
  return elfLoaderFor(firmware, latest);
}
